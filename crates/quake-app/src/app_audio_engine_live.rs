// NEEDS-LIB-REGISTRATION: add `pub mod app_audio_engine_live;` to crates/quake-app/src/lib.rs (orchestrator-owned; this task must not edit lib.rs).
// SPDX-License-Identifier: GPL-2.0-or-later
//! Application audio engine orchestration, live.
//! Port of `src/app/bootstrap/audio.ts` (`ApplicationAudio`,
//! `ActorAudio`, `StaticAudio`, `ApplicationAudioSeatEvents`,
//! `ApplicationAudioCommand`, `ApplicationAudioOptions`) as the
//! `UnifiedAudio` engine orchestration layer.
//!
//! `quake-app` does not depend on `quake-audio`, so the
//! [`UnifiedAudioEngine`] seam mirrors the `quake-audio::engine`
//! `UnifiedAudio` surface that `ApplicationAudio` drives (play,
//! loop, stop, statics, listeners, output, pump). Hosts wire the
//! real engine; tests and headless runs use a recording fake.
//! Admission queues (UI, effect, cgame) are bounded
//! `EventRing`s at the TS capacities, drained with a cursor and
//! retired each frame, and random picks use the exact
//! `GameRandom` stream.
//! Pure kernels are reused, not re-declared: output fallback and
//! volume clamping from [`crate::app_audio_host`], music
//! selection/playback from [`crate::app_audio_music_host`],
//! the command table and menu paths from `audio_commands` /
//! `scores`. Sound banks and content mounts stay behind the
//! [`SoundResolver`] seam (TS `SoundBank` / `MountedContent`).

use std::collections::{HashMap, HashSet};

use quake_contracts::identity::{ActorId, SeatId};
use quake_contracts::math::{Axis, Vec3, ZERO_VEC3};
use quake_core::game_numeric::GameRandom;
use quake_foundation::{EventCursor, EventRing};

use crate::app_audio_host::{
    clamp_volume, geometry_acoustics_enabled, open_output_device, unique_by_actor,
    AudioOutputFormat, DEFAULT_EFFECTS_VOLUME,
};
use crate::app_audio_music_host::{
    ApplicationMusicHost, MusicControls, MusicPlaybackHost, MusicSource, PlaybackReason,
    DEFAULT_MUSIC_GAIN,
};
use crate::audio_commands::APPLICATION_AUDIO_COMMANDS;
use crate::music_settings::{read_music_settings, MusicPreferences};
use crate::scores::{menu_sound_path, world_music_track};

/// Effect/music volume default (`private volume = 0.7` in TS).
pub const DEFAULT_VOLUME: f64 = DEFAULT_EFFECTS_VOLUME;

/// UI-sound ring capacity (`new EventRing(1024)` in TS).
pub const UI_SOUND_CAPACITY: usize = 1024;
/// Effect-sound ring capacity (`new EventRing(8192)` in TS).
pub const EFFECT_SOUND_CAPACITY: usize = 8192;
/// Cgame-frame ring capacity (`new EventRing(1024)` in TS).
pub const CGAME_FRAME_CAPACITY: usize = 1024;

/// Q3 footstep path table (`Q3_FOOTSTEP_PATHS` in
/// `content/q3/presentation/character-resources.ts`):
/// `(kind, file-stem)` pairs. `preloadCharacterFootsteps`
/// warms the selected kind plus `splash` and `metal`.
pub const Q3_FOOTSTEP_PATHS: &[(&str, &str)] = &[
    ("normal", "step"),
    ("boot", "boot"),
    ("flesh", "flesh"),
    ("mech", "mech"),
    ("energy", "energy"),
    ("splash", "splash"),
    ("metal", "clank"),
];

/// Six-significant-digit volume text (`Number(x.toPrecision(6))`
/// in the `soundinfo` command in TS).
pub fn soundinfo_volume(value: f64) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    let abs = value.abs();
    // Significant-digit formatting mirroring `toPrecision(6)`:
    // pick decimals so 6 significant digits are retained, then
    // strip trailing zeros like `Number(...)` printing.
    let exponent = abs.log10().floor() as i32;
    let decimals = if exponent >= 0 {
        (5 - exponent).max(0) as usize
    } else {
        (5 - exponent) as usize
    };
    let formatted = format!("{:.*}", decimals, value);
    let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" || trimmed.is_empty() {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Q3 `EntityEvent` codes (`movement/q3/constants.ts`).
pub mod ev {
    pub const FOOTSTEP: i64 = 1;
    pub const FOOTSTEP_METAL: i64 = 2;
    pub const FOOTSPLASH: i64 = 3;
    pub const FOOTWADE: i64 = 4;
    pub const SWIM: i64 = 5;
    pub const FALL_SHORT: i64 = 10;
    pub const FALL_MEDIUM: i64 = 11;
    pub const FALL_FAR: i64 = 12;
    pub const JUMP_PAD: i64 = 13;
    pub const JUMP: i64 = 14;
    pub const WATER_TOUCH: i64 = 15;
    pub const WATER_LEAVE: i64 = 16;
    pub const WATER_UNDER: i64 = 17;
    pub const WATER_CLEAR: i64 = 18;
    pub const ITEM_PICKUP: i64 = 19;
    pub const CHANGE_WEAPON: i64 = 22;
    pub const ITEM_RESPAWN: i64 = 40;
    pub const ITEM_POP: i64 = 41;
    pub const PLAYER_TELEPORT_IN: i64 = 42;
    pub const PLAYER_TELEPORT_OUT: i64 = 43;
    pub const PAIN: i64 = 56;
    pub const DEATH1: i64 = 57;
    pub const DEATH2: i64 = 58;
    pub const DEATH3: i64 = 59;
    pub const GIB_PLAYER: i64 = 64;
    pub const STOPLOOPINGSOUND: i64 = 75;
    pub const TAUNT: i64 = 76;
    /// `EV_PAIN`..`EV_TAUNT_FOLLOWME` carry the entity-flag bits.
    pub const ENTITY_MASK: i64 = !0x300;
}

/// Sound audience (`AudioAudience` in `audio/types.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum AudioAudience {
    World,
    Seat(SeatId),
}

/// Engine listener (`AudioListener` in `audio/types.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct AudioListener {
    pub seat: SeatId,
    pub actor: Option<ActorId>,
    pub origin: Vec3,
    pub axis: Axis,
    pub gain: f64,
    pub underwater: bool,
}

/// Loaded sound asset (`SoundAsset` in `audio/types.ts`); the
/// host-owned resource reference is the identity the engine
/// never reads beyond `name`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedSound {
    pub name: String,
    pub resource: String,
}

/// Sound origin (`SoundOrigin` in `audio/types.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum SoundOrigin {
    Local,
    Fixed { position: Vec3 },
    Actor { actor: ActorId },
}

/// One-shot play request (`PlaySound` in `audio/types.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct PlaySound {
    pub owner: Option<String>,
    pub sound: LoadedSound,
    pub family: String,
    pub actor: Option<ActorId>,
    pub origin: SoundOrigin,
    pub audience: AudioAudience,
    pub channel: i64,
    pub volume: f64,
    pub attenuation: f64,
    pub delay_seconds: f64,
}

/// Persistent loop request (`LoopSound` in `audio/types.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct LoopSound {
    pub owner: Option<String>,
    pub sound: LoadedSound,
    pub family: String,
    pub actor: ActorId,
    pub origin: SoundOrigin,
    pub audience: AudioAudience,
    pub volume: f64,
    pub attenuation: f64,
    pub velocity: Vec3,
    pub frame_number: i64,
}

/// Engine output configuration (`SdlAudioDevice` state in
/// `platform/audio.ts`, as read by `soundinfo`).
#[derive(Clone, Debug, PartialEq)]
pub struct OutputInfo {
    pub device_name: Option<String>,
    pub sample_rate: i64,
    pub channels: i64,
    pub sample_bits: i64,
    pub buffer_frames: i64,
    pub maximum_queued_frames: i64,
}

/// Host seam for the `UnifiedAudio` engine (`audio/engine.ts`):
/// every call `ApplicationAudio` makes on `this.engine`.
pub trait UnifiedAudioEngine {
    fn open_device(&mut self, device: Option<&str>) -> Result<(), String>;
    fn output_format(&self) -> AudioOutputFormat;
    fn selected_output(&self) -> Option<String>;
    fn output_device_names(&self) -> Vec<String>;
    fn output_state(&self) -> String;
    fn output_configuration(&self) -> Option<OutputInfo>;
    fn queued_frames(&self) -> i64;
    fn sample_clock(&self) -> i64;
    fn select_output(
        &mut self,
        device: Option<&str>,
        format: AudioOutputFormat,
        restart: bool,
    ) -> Result<(), String>;
    fn select_output_format(
        &mut self,
        device: Option<&str>,
        format: AudioOutputFormat,
    ) -> Result<(), String> {
        self.select_output(device, format, false)
    }
    fn detach_output(&mut self) -> Result<(), String>;
    fn prepare_output_transfer(&mut self) -> Result<(), String>;
    fn set_geometry_transmission(&mut self, enabled: bool);
    fn set_effects_volume(&mut self, gain: f64);
    fn set_doppler_enabled(&mut self, enabled: bool);
    fn set_listeners(&mut self, listeners: &[AudioListener]) -> Result<(), String>;
    fn update_actor(&mut self, actor: &ActorId, origin: Vec3) -> Result<(), String>;
    fn retire_absent_actors(&mut self, live: &[ActorId]) -> Result<(), String>;
    fn play(&mut self, request: &PlaySound) -> Result<i64, String>;
    fn start_loop(&mut self, request: &LoopSound) -> Result<(), String>;
    fn stop_loop(&mut self, actor: &ActorId, audience: &AudioAudience, owner: Option<&str>);
    fn stop_sound(&mut self, actor: &ActorId, channel: Option<i64>, audience: &AudioAudience);
    fn stop_all(&mut self);
    fn stop_music(&mut self, id: &str);
    fn update_music(&mut self);
    fn add_static_sound(
        &mut self,
        seat: &SeatId,
        sound: &LoadedSound,
        origin: Vec3,
        volume: i64,
        attenuation: i64,
        key: i64,
    ) -> Result<(), String>;
    fn remove_static_sound(&mut self, seat: &SeatId, key: i64) -> Result<(), String>;
    fn update_ambient(
        &mut self,
        seat: &SeatId,
        sounds: &[LoadedSound],
        ambient: &[i64; 2],
        seconds: f64,
    ) -> Result<(), String>;
    fn set_environment(&mut self, seat: &SeatId) -> Result<(), String>;
    fn update_q3_seat_actor(
        &mut self,
        seat: &SeatId,
        actor: &ActorId,
        origin: Vec3,
        owner: Option<PresentationOwner>,
    );
    fn clear_q3_seat_loops(
        &mut self,
        seat: &SeatId,
        kill_all: bool,
        owner: Option<PresentationOwner>,
    );
    fn stop_q3_seat_loop(
        &mut self,
        seat: &SeatId,
        actor: &ActorId,
        owner: Option<PresentationOwner>,
    );
    fn release_q3_seat_owner(&mut self, seat: &SeatId, owner: PresentationOwner);
    fn begin_loop_frame(&mut self);
    fn end_loop_frame(&mut self) -> Result<(), String>;
    fn reset_round(&mut self) -> Result<(), String>;
    fn pump(&mut self, ahead_frames: Option<i64>, measured_work_ms: f64) -> Result<i64, String>;
    fn close(&mut self);
}

/// Host seam for sound banks and content mounts (TS `SoundBank`
/// and `LoadedApplicationContent.forContent`).
pub trait SoundResolver {
    fn resolve(
        &mut self,
        content: &str,
        path: &str,
        family: &str,
        model: &str,
    ) -> Option<LoadedSound>;
    /// `this.print` for missing-sound warnings.
    fn warn(&mut self, text: &str);
}

/// Presentation owner (`PresentationOwner` in
/// `contracts/presentation.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresentationOwner {
    pub provider: String,
    pub generation: i64,
}

/// `presentationOwnerKey` (`contracts/presentation.ts`).
pub fn presentation_owner_key(owner: Option<&PresentationOwner>) -> String {
    match owner {
        None => "primary".to_string(),
        Some(owner) => format!(
            "[\"{}\", {}]",
            owner.provider.replace('\\', "\\\\").replace('"', "\\\""),
            owner.generation
        ),
    }
}

/// `samePresentationOwner` (`contracts/presentation.ts`).
pub fn same_presentation_owner(
    left: Option<&PresentationOwner>,
    right: &PresentationOwner,
) -> bool {
    left.is_some_and(|owner| {
        owner.provider == right.provider && owner.generation == right.generation
    })
}

/// Drain one admission ring through its cursor, then retire
/// the freed prefix (`ring.take(cursor); ring.retire()` in TS
/// `frame`). Records admitted after the take wait for the next
/// frame.
fn take_ring<T: Clone>(ring: &mut EventRing<T>, cursor: &mut EventCursor) -> Vec<T> {
    let taken = ring.take(cursor);
    ring.retire();
    taken
}

/// Reset one admission ring and rewind its cursor handle to the
/// ring's tracked position (`ring.reset()` in TS, whose cursor
/// objects rewind in place).
fn reset_ring<T>(ring: &mut EventRing<T>, cursor: &mut EventCursor) {
    ring.reset();
    cursor.next = ring.first();
}

/// `ApplicationAudioCommand` (`audio.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct ApplicationAudioCommand {
    pub name: String,
    pub args: Vec<String>,
    pub seat: Option<SeatId>,
    pub registrations: Vec<(String, Option<LoadedSound>)>,
    /// Per-request print sink (`print?` in TS): when present, console
    /// output is captured here via [`ApplicationAudioLive::command_with_print`]
    /// instead of the [`SoundResolver::warn`] seam (`this.print` in TS).
    pub print: Option<String>,
}

impl ApplicationAudioCommand {
    /// Command without a per-request print override (`print` is `None`).
    pub fn new(
        name: impl Into<String>,
        args: Vec<String>,
        seat: Option<SeatId>,
        registrations: Vec<(String, Option<LoadedSound>)>,
    ) -> Self {
        Self {
            name: name.into(),
            args,
            seat,
            registrations,
            print: None,
        }
    }
}

/// `ApplicationAudioOptions` (`audio.ts`): optional constructor
/// overrides, resolved with TS defaults (`q3TeamGame` false,
/// `deferOutput` false, `deviceName` null, `effectsVolume` 0.7,
/// `musicVolume` the music default 0.25).
#[derive(Clone, Debug, Default)]
pub struct ApplicationAudioOptions {
    /// `q3TeamGame` in TS is a live `() => boolean`; sampled at
    /// construction here (`set_q3_team_game` re-samples later).
    pub q3_team_game: Option<bool>,
    /// `musicControls` in TS; owned by the pre-built music seam.
    pub music_controls: Option<MusicControls>,
    /// `outputFormat` in TS; owned by the pre-built engine seam.
    pub output_format: Option<AudioOutputFormat>,
    /// `deferOutput === true` skips opening the output device.
    pub defer_output: bool,
    /// `deviceName ?? null` in TS: absent and explicit null both
    /// open the system default.
    pub device_name: Option<String>,
    /// `effectsVolume ?? 0.7` in TS.
    pub effects_volume: Option<f64>,
    /// `musicVolume ?? music.volume` (0.25) in TS.
    pub music_volume: Option<f64>,
}

impl ApplicationAudioOptions {
    /// TS defaults: effects 0.7, music 0.25, system default device.
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_effects_volume(mut self, value: f64) -> Self {
        self.effects_volume = Some(value);
        self
    }

    pub fn with_music_volume(mut self, value: f64) -> Self {
        self.music_volume = Some(value);
        self
    }

    pub fn with_device_name(mut self, value: Option<String>) -> Self {
        self.device_name = value;
        self
    }

    pub fn with_defer_output(mut self, value: bool) -> Self {
        self.defer_output = value;
        self
    }
}

/// Write the active format into `(rate, bits, channels)` cvar values
/// (`writeAudioOutputCvars` in `audio/output-settings.ts`).
pub fn output_format_cvars(format: AudioOutputFormat) -> (i64, i64, i64) {
    match format {
        AudioOutputFormat::Mono16 => (44100, 16, 1),
        AudioOutputFormat::Stereo16 => (44100, 16, 2),
    }
}

/// Read a format from `(rate, bits, channels)` cvar values
/// (`readAudioOutputCvars` in `audio/output-settings.ts`).
pub fn output_format_from_cvars(cvars: (i64, i64, i64)) -> AudioOutputFormat {
    let (_, _, channels) = cvars;
    if channels == 1 {
        AudioOutputFormat::Mono16
    } else {
        AudioOutputFormat::Stereo16
    }
}

/// Per-actor audio state (`ActorAudio` in `audio.ts`).
#[derive(Clone, Debug)]
pub struct ActorAudio {
    pub actor: ActorId,
    pub model: String,
    pub underwater: Option<bool>,
    pub chase: Option<ActorId>,
    pub pain_time: i64,
}

/// Static (ambient) sound (`StaticAudio` in `audio.ts`).
#[derive(Clone, Debug)]
pub struct StaticAudio {
    pub key: i64,
    pub owner: Option<PresentationOwner>,
    pub audience: AudioAudience,
    pub sound: LoadedSound,
    pub origin: Vec3,
    pub volume: i64,
    pub attenuation: i64,
    pub seats: Vec<SeatId>,
}

/// Persistent loop entry (`LoopSound` plus the presentation
/// owner in `audio.ts`).
#[derive(Clone, Debug)]
pub struct LoopEntry {
    pub presentation_owner: Option<PresentationOwner>,
    pub sound: LoadedSound,
    pub family: String,
    pub actor: ActorId,
    pub loop_owner: Option<String>,
    pub audience: AudioAudience,
    pub volume: f64,
    pub attenuation: f64,
}

/// Effect-sound playback (`ApplicationEffectSound` in `audio.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum EffectPlayback {
    Once,
    Actor { actor: ActorId },
    FixedLoop { actor: ActorId, velocity: Vec3 },
}

/// One effect sound (`SourceEffectSound` in `effects/q3.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct EffectSound {
    pub content: String,
    pub family: String,
    pub path: String,
    pub origin: Vec3,
    pub channel: i64,
    pub volume: f64,
    pub playback: EffectPlayback,
}

/// Cgame audio operation (`Q3SeatAudioFrame` in `audio/q3.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum CgameOp {
    Play { sound: PlaySound },
    Loop { sound: LoopSound },
    Position { actor: ActorId, origin: Vec3 },
    ClearLoops { kill_all: bool },
    StopLoop { actor: ActorId },
    ReleaseOwner,
}

/// One seat's cgame audio frame.
#[derive(Clone, Debug, PartialEq)]
pub struct CgameFrame {
    pub seat: SeatId,
    pub owner: Option<PresentationOwner>,
    pub content: String,
    pub operations: Vec<CgameOp>,
}

/// Q1 sound channel (`sourceSoundChannel` in `audio/types.ts`).
pub fn q1_sound_channel(channel: &str) -> i64 {
    match channel {
        "auto" => 0,
        "weapon" => 1,
        "voice" => 2,
        "item" => 3,
        _ => 4,
    }
}

/// World body (snapshot leg of `WorldSnapshot` in
/// `contracts/session.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct SnapshotBody {
    pub actor: ActorId,
    pub origin: Vec3,
}

/// World snapshot subset (`WorldSnapshot` in
/// `contracts/session.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub actors: Vec<ActorId>,
    pub bodies: Vec<SnapshotBody>,
    pub frame: i64,
    pub elapsed_ms: f64,
    pub elapsed_is_ms: bool,
    /// Q1 leaf ambient weights (`[water, wind]`).
    pub ambient: [i64; 2],
}

/// Owner lifecycle event (`presentation-owner` in `audio.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnerKind {
    Retired,
    Refreshed,
    Other,
}

/// Simulation presentation event (`SimulationPresentationEvent`)
/// in the shapes `ApplicationAudio.receive` routes.
#[derive(Clone, Debug, PartialEq)]
pub enum PresEvent {
    Owner {
        owner: PresentationOwner,
        kind: OwnerKind,
        sequence: i64,
    },
    Music {
        owner: Option<PresentationOwner>,
        content: String,
        track: String,
        paused: Option<bool>,
    },
    Q1Sound {
        owner: Option<PresentationOwner>,
        content: String,
        path: String,
        actor: Option<ActorId>,
        origin: Option<Vec3>,
        channel: String,
        channel_number: Option<i64>,
        volume: f64,
        attenuation: f64,
    },
    Q1StopSound {
        owner: Option<PresentationOwner>,
        actor: ActorId,
        channel: String,
    },
    Q1Ambient {
        owner: Option<PresentationOwner>,
        content: String,
        path: String,
        origin: Vec3,
        volume: f64,
        attenuation: f64,
    },
    Q1Finale {
        owner: Option<PresentationOwner>,
        content: String,
        track: i64,
    },
    Q2Sound {
        owner: Option<PresentationOwner>,
        content: String,
        path: String,
        actor: Option<ActorId>,
        origin: Option<Vec3>,
        channel: i64,
        volume: f64,
        attenuation: f64,
        loop_mode: Option<String>,
        loop_owner: Option<String>,
    },
    Q2Music {
        owner: Option<PresentationOwner>,
        content: String,
        track: String,
    },
    Q2MonsterMuzzle {
        owner: Option<PresentationOwner>,
        content: String,
        flash: i64,
        actor: ActorId,
        rerelease: bool,
    },
    Q2EntityEvent {
        owner: Option<PresentationOwner>,
        content: String,
        event: i64,
        actor: ActorId,
    },
    Q2Chat {
        owner: Option<PresentationOwner>,
        content: String,
        actor: Option<ActorId>,
    },
    Q2Userinfo {
        owner: Option<PresentationOwner>,
        actor: ActorId,
        skin: String,
        name: String,
    },
    Q2View {
        owner: Option<PresentationOwner>,
        actor: ActorId,
        underwater: bool,
    },
    Q2Chase {
        owner: Option<PresentationOwner>,
        actor: ActorId,
        target: Option<ActorId>,
    },
    Q2Muzzle {
        owner: Option<PresentationOwner>,
        content: String,
        flash: i64,
        silenced: bool,
        actor: ActorId,
        rerelease: bool,
    },
    Q2MissionObjective {
        owner: Option<PresentationOwner>,
        content: String,
        actor: Option<ActorId>,
        talk_sound: bool,
    },
    Q3Character {
        owner: Option<PresentationOwner>,
        content: String,
        actor: ActorId,
        event: i64,
        parameter: i64,
        time_ms: i64,
    },
}

impl PresEvent {
    fn owner(&self) -> Option<&PresentationOwner> {
        match self {
            PresEvent::Owner { owner, .. } => Some(owner),
            PresEvent::Music { owner, .. }
            | PresEvent::Q1Sound { owner, .. }
            | PresEvent::Q1StopSound { owner, .. }
            | PresEvent::Q1Ambient { owner, .. }
            | PresEvent::Q1Finale { owner, .. }
            | PresEvent::Q2Sound { owner, .. }
            | PresEvent::Q2Music { owner, .. }
            | PresEvent::Q2MonsterMuzzle { owner, .. }
            | PresEvent::Q2EntityEvent { owner, .. }
            | PresEvent::Q2Chat { owner, .. }
            | PresEvent::Q2Userinfo { owner, .. }
            | PresEvent::Q2View { owner, .. }
            | PresEvent::Q2Chase { owner, .. }
            | PresEvent::Q2Muzzle { owner, .. }
            | PresEvent::Q2MissionObjective { owner, .. }
            | PresEvent::Q3Character { owner, .. } => owner.as_ref(),
        }
    }
}

/// One seat's presentation batch (`ApplicationAudioSeatEvents`).
#[derive(Clone, Debug, PartialEq)]
pub struct SeatBatch {
    pub seat: SeatId,
    pub snapshot: Snapshot,
    pub events: Vec<PresEvent>,
    pub music: bool,
    pub effect_sounds: Vec<EffectSound>,
}

/// Music content descriptor (`MusicSource` plus the Q2
/// playlist in `audio.ts` `playMusic`).
#[derive(Clone, Debug, PartialEq)]
pub struct MusicContent {
    pub content: String,
    pub family: String,
    pub edition: String,
    pub campaign: String,
    pub tracks: Vec<String>,
    pub has_fallback: bool,
}

/// `ApplicationAudio` live class over a [`UnifiedAudioEngine`].
///
/// The `UnifiedAudio` engine, sound banks, and music player stay
/// behind the [`UnifiedAudioEngine`] / [`MusicPlaybackHost`] /
/// [`SoundResolver`] seams; output fallback, volume shadowing,
/// owner retirement, listener merging, and frame ordering are
/// real.
pub struct ApplicationAudioLive<E: UnifiedAudioEngine, M: MusicPlaybackHost, R: SoundResolver> {
    engine: E,
    music: ApplicationMusicHost<M>,
    resolver: R,
    seed: u32,
    random: GameRandom,
    character_model: String,
    q3_team_game: bool,
    banks: HashSet<String>,
    sounds: HashMap<String, Option<LoadedSound>>,
    footsteps: HashMap<String, String>,
    warned: HashSet<String>,
    actor_audio: HashMap<(u32, u32), ActorAudio>,
    statics: Vec<StaticAudio>,
    next_static_key: i64,
    retired_owners: HashSet<String>,
    owner_revisions: HashMap<String, i64>,
    music_owner: Option<PresentationOwner>,
    pause_owner: Option<PresentationOwner>,
    music_request: u64,
    loops: Vec<LoopEntry>,
    ui_sounds: EventRing<(SeatId, String)>,
    ui_sounds_cursor: EventCursor,
    effect_sounds: EventRing<EffectSound>,
    effect_sounds_cursor: EventCursor,
    cgame_frames: EventRing<CgameFrame>,
    cgame_frames_cursor: EventCursor,
    music_settings: MusicPreferences,
    listeners: Vec<AudioListener>,
    seat_scenes: Vec<SeatId>,
    snapshot: Option<Snapshot>,
    environment_prepared: bool,
    environment_seats: Vec<SeatId>,
    volume: f64,
    music_volume: f64,
    volume_cvars: Option<(Option<f64>, Option<f64>)>,
    output_cvars: Option<(i64, i64, i64)>,
    geometry_enabled: bool,
    closed: bool,
    haptics_bound: bool,
    defer_output: bool,
    audio_content: String,
    audio_family: String,
    character_content: String,
    character_family: String,
    map_entities_content: String,
    map_family: String,
    q1_bsp: bool,
    world_music: Option<String>,
    world_sounds: Option<String>,
    q3_footstep_kind: String,
    /// Construction options (`ApplicationAudioOptions` in TS).
    options: ApplicationAudioOptions,
}

/// `ApplicationAudio` (`audio.ts`): the live class over a
/// [`UnifiedAudioEngine`] (alias for [`ApplicationAudioLive`]).
pub type ApplicationAudio<E, M, R> = ApplicationAudioLive<E, M, R>;

impl<E: UnifiedAudioEngine, M: MusicPlaybackHost, R: SoundResolver> ApplicationAudioLive<E, M, R> {
    /// `ApplicationAudio` constructor (output opened unless
    /// `defer_output`; a named device falls back to the default
    /// with a printed warning, mirroring `open_output_device`).
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        engine: E,
        music: ApplicationMusicHost<M>,
        resolver: R,
        seed: u32,
        character_model: &str,
        doppler_source: bool,
        device_name: Option<&str>,
        defer_output: bool,
        effects_volume: f64,
        music_volume: f64,
        audio_content: &str,
        audio_family: &str,
        character_content: &str,
        character_family: &str,
        map_entities_content: &str,
        map_family: &str,
        q1_bsp: bool,
    ) -> Result<Self, String> {
        let mut ui_sounds = EventRing::new(UI_SOUND_CAPACITY);
        let ui_sounds_cursor = ui_sounds.open_cursor(false);
        let mut effect_sounds = EventRing::new(EFFECT_SOUND_CAPACITY);
        let effect_sounds_cursor = effect_sounds.open_cursor(false);
        let mut cgame_frames = EventRing::new(CGAME_FRAME_CAPACITY);
        let cgame_frames_cursor = cgame_frames.open_cursor(false);
        let mut live = Self {
            engine,
            music,
            resolver,
            seed,
            random: GameRandom::new(i64::from(seed)),
            character_model: character_model.to_string(),
            q3_team_game: false,
            banks: HashSet::new(),
            sounds: HashMap::new(),
            footsteps: HashMap::new(),
            warned: HashSet::new(),
            actor_audio: HashMap::new(),
            statics: Vec::new(),
            next_static_key: 1,
            retired_owners: HashSet::new(),
            owner_revisions: HashMap::new(),
            music_owner: None,
            pause_owner: None,
            music_request: 0,
            loops: Vec::new(),
            ui_sounds,
            ui_sounds_cursor,
            effect_sounds,
            effect_sounds_cursor,
            cgame_frames,
            cgame_frames_cursor,
            music_settings: read_music_settings(None, None),
            listeners: Vec::new(),
            seat_scenes: Vec::new(),
            snapshot: None,
            environment_prepared: false,
            environment_seats: Vec::new(),
            volume: DEFAULT_VOLUME,
            music_volume: DEFAULT_VOLUME,
            volume_cvars: None,
            output_cvars: None,
            geometry_enabled: false,
            closed: false,
            haptics_bound: false,
            defer_output,
            audio_content: audio_content.to_string(),
            audio_family: audio_family.to_string(),
            character_content: character_content.to_string(),
            character_family: character_family.to_string(),
            map_entities_content: map_entities_content.to_string(),
            map_family: map_family.to_string(),
            q1_bsp,
            world_music: None,
            world_sounds: None,
            q3_footstep_kind: "normal".to_string(),
            options: ApplicationAudioOptions {
                q3_team_game: Some(false),
                music_controls: None,
                output_format: None,
                defer_output,
                device_name: device_name.map(|value| value.to_string()),
                effects_volume: Some(effects_volume),
                music_volume: Some(music_volume),
            },
        };
        live.engine.set_doppler_enabled(doppler_source);
        live.volume = effects_volume;
        live.music_volume = music_volume;
        live.engine.set_effects_volume(effects_volume);
        let _ = live.music.set_volume(music_volume);
        if defer_output {
            return Ok(live);
        }
        let try_open = |device: Option<&str>| live.engine.open_device(device);
        let outcome = open_output_device(device_name, try_open);
        match outcome {
            Ok(outcome) => {
                if let Some(warning) = outcome.warning {
                    live.resolver.warn(&warning);
                }
                Ok(live)
            }
            Err(error) => Err(error),
        }
    }

    /// `ApplicationAudio` constructor with [`ApplicationAudioOptions`]
    /// (TS `options: ApplicationAudioOptions = {}`): resolves the
    /// TS defaults (`?? 0.7` / `?? 0.25` / `?? null` / `?? false`)
    /// and delegates to [`Self::new`] with the resolved scalars.
    /// `output_format` and `music_controls` ride the pre-built
    /// engine and music seams (TS passes them into `UnifiedAudio` /
    /// `ApplicationMusic` before this object exists); they are
    /// retained in [`Self::options`] for host queries.
    #[allow(clippy::too_many_arguments)]
    pub fn new_with_options(
        engine: E,
        music: ApplicationMusicHost<M>,
        resolver: R,
        seed: u32,
        character_model: &str,
        doppler_source: bool,
        options: ApplicationAudioOptions,
        audio_content: &str,
        audio_family: &str,
        character_content: &str,
        character_family: &str,
        map_entities_content: &str,
        map_family: &str,
        q1_bsp: bool,
    ) -> Result<Self, String> {
        let effects_volume = options.effects_volume.unwrap_or(DEFAULT_VOLUME);
        let music_volume = options.music_volume.unwrap_or(DEFAULT_MUSIC_GAIN);
        let defer_output = options.defer_output;
        let device_name = options.device_name.clone();
        let mut live = Self::new(
            engine,
            music,
            resolver,
            seed,
            character_model,
            doppler_source,
            device_name.as_deref(),
            defer_output,
            effects_volume,
            music_volume,
            audio_content,
            audio_family,
            character_content,
            character_family,
            map_entities_content,
            map_family,
            q1_bsp,
        )?;
        live.options = options.clone();
        live.q3_team_game = options.q3_team_game.unwrap_or(false);
        Ok(live)
    }

    /// Construction options (`ApplicationAudioOptions` in TS).
    pub fn options(&self) -> &ApplicationAudioOptions {
        &self.options
    }

    /// Session seed (`GameRandom` seed in TS).
    pub fn seed(&self) -> u32 {
        self.seed
    }

    /// Next `GameRandom.rand()` value: the exact bg_lib stream
    /// (`seed & 0x7fff`, so `% 5` / `& 3` picks in the Q2 and
    /// footstep tables match TS).
    fn rand(&mut self) -> i64 {
        i64::from(self.random.rand())
    }

    /// `prepareOutputTransfer` (`audio.ts`): hands the output
    /// device to the next engine.
    pub fn prepare_output_transfer(&mut self) -> Result<(), String> {
        self.engine.prepare_output_transfer()
    }

    /// Engine output format (`get outputFormat()` in TS).
    pub fn output_format(&self) -> AudioOutputFormat {
        self.engine.output_format()
    }

    /// Bind the output cvars for format persistence
    /// (`bindOutputCvars` in TS; parsed `(rate, bits, channels)`
    /// here because `quake-app` cannot depend on `quake-core`
    /// cvar parsing beyond values).
    pub fn bind_output_cvars(&mut self, cvars: Option<(i64, i64, i64)>) {
        self.output_cvars = cvars;
    }

    /// `selectOutputFormat` (`audio.ts`): select, then persist
    /// the active format into the bound output cvars
    /// (`writeAudioOutputCvars(this.outputCvars, this.outputFormat)`).
    pub fn select_output_format(&mut self, format: AudioOutputFormat) -> Result<(), String> {
        let device = self.engine.selected_output();
        self.engine
            .select_output_format(device.as_deref(), format)?;
        if self.output_cvars.is_some() {
            self.output_cvars = Some(output_format_cvars(self.output_format()));
        }
        Ok(())
    }

    /// Bound output cvars (`outputCvars` in TS).
    pub fn output_cvars(&self) -> Option<(i64, i64, i64)> {
        self.output_cvars
    }

    /// `restartOutput` (`audio.ts`): reselect from bound cvars
    /// when present (`readAudioOutputCvars(this.outputCvars)`),
    /// else keep the active format.
    pub fn restart_output(&mut self) -> Result<(), String> {
        let format = match self.output_cvars {
            Some(cvars) => output_format_from_cvars(cvars),
            None => self.output_format(),
        };
        let device = self.engine.selected_output();
        self.engine.select_output(device.as_deref(), format, true)
    }

    /// Selected output device (`get selectedOutput()` in TS).
    pub fn selected_output(&self) -> Option<String> {
        self.engine.selected_output()
    }

    /// Output device names (`outputDeviceNames()` in TS).
    pub fn output_device_names(&self) -> Vec<String> {
        self.engine.output_device_names()
    }

    /// `selectOutput` (`audio.ts`).
    pub fn select_output(&mut self, device: Option<&str>) -> Result<(), String> {
        let format = self.output_format();
        self.engine.select_output(device, format, false)
    }

    /// `detachOutput` (`audio.ts`).
    pub fn detach_output(&mut self) -> Result<(), String> {
        self.engine.detach_output()
    }

    /// Bind haptics (`bindHaptics` in TS): enables the
    /// `soundHaptics` gate for actor sounds in this seat.
    pub fn bind_haptics(&mut self) {
        self.haptics_bound = true;
    }

    /// Whether haptics are bound (`haptics !== null` in TS).
    pub fn haptics_bound(&self) -> bool {
        self.haptics_bound
    }

    /// `prepareEnvironment` (`audio.ts`): arm transmission and
    /// the reverb definitions behind the engine seam.
    pub fn prepare_environment(&mut self) {
        self.environment_prepared = true;
        self.engine.set_geometry_transmission(self.geometry_enabled);
    }

    /// `syncGeometry` (`audio.ts`): transmission follows
    /// `s_geometryAcoustics`.
    pub fn sync_geometry(&mut self, cvar: Option<f64>) -> bool {
        let enabled = geometry_acoustics_enabled(cvar);
        if enabled != self.geometry_enabled {
            self.geometry_enabled = enabled;
            self.engine
                .set_geometry_transmission(enabled && self.environment_prepared);
        }
        self.geometry_enabled
    }

    /// `bindVolumeCvars` (`audio.ts`): only binds when both
    /// `volume` and `bgmvolume` exist.
    pub fn bind_volume_cvars(&mut self, volume: Option<f64>, bgmvolume: Option<f64>) {
        if volume.is_none() || bgmvolume.is_none() {
            return;
        }
        self.volume_cvars = Some((volume, bgmvolume));
        let effects = self.effects_volume();
        let music = self.music_volume();
        self.engine.set_effects_volume(effects);
        let _ = self.music.set_volume(music);
    }

    /// Bind the music settings cvars (`readMusicSettings` over
    /// the bound registry in TS; parsed values here, matching
    /// the `music_settings` seam). Unbound, the preferences are
    /// the TS defaults: shuffle off, menu track `auto`.
    pub fn bind_music_settings(&mut self, shuffle: Option<i64>, menu_track: Option<&str>) {
        self.music_settings = read_music_settings(shuffle, menu_track);
    }

    /// Music preferences (`get musicPreferences()` in TS).
    pub fn music_preferences(&self) -> MusicPreferences {
        self.music_settings.clone()
    }

    /// `get effectsVolume()` in TS (cvar shadows the local
    /// field while bound).
    pub fn effects_volume(&self) -> f64 {
        match &self.volume_cvars {
            Some((volume, _)) => clamp_volume(volume.unwrap_or(self.volume)),
            None => self.volume,
        }
    }

    /// `set effectsVolume(value)` in TS.
    pub fn set_effects_volume(&mut self, value: f64) {
        self.volume = value;
        if let Some((volume, _)) = &mut self.volume_cvars {
            *volume = Some(value);
        }
        self.engine.set_effects_volume(value);
    }

    /// `get musicVolume()` in TS.
    pub fn music_volume(&self) -> f64 {
        match &self.volume_cvars {
            Some((_, bgmvolume)) => clamp_volume(bgmvolume.unwrap_or(self.music_volume)),
            None => self.music_volume,
        }
    }

    /// `set musicVolume(value)` in TS.
    pub fn set_music_volume(&mut self, value: f64) {
        self.music_volume = value;
        if let Some((_, bgmvolume)) = &mut self.volume_cvars {
            *bgmvolume = Some(value);
        }
        let _ = self.music.set_volume(value);
    }

    /// Queue one UI sound (`uiSound` in TS): admitted to the
    /// bounded ring; admission past [`UI_SOUND_CAPACITY`]
    /// undrained sounds fails like the TS `admit` RangeError.
    pub fn ui_sound(&mut self, seat: SeatId, sound: &str) {
        self.ui_sounds.admit((seat, sound.to_string()));
    }

    /// Admit effect sounds (`receiveEffectSounds` in TS): an
    /// empty batch admits nothing; a batch is all-or-nothing
    /// against [`EFFECT_SOUND_CAPACITY`].
    pub fn receive_effect_sounds(&mut self, sounds: Vec<EffectSound>) {
        if !sounds.is_empty() {
            self.effect_sounds.admit_all(&sounds);
        }
    }

    /// Admit one cgame frame (`receiveCgameFrame` in TS):
    /// bounded by [`CGAME_FRAME_CAPACITY`] undrained frames.
    pub fn receive_cgame_frame(&mut self, frame: CgameFrame) {
        self.cgame_frames.admit(frame);
    }

    /// Whether the audio system is closed (`close()` in TS).
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    fn actor(&mut self, actor: &ActorId) -> &mut ActorAudio {
        let key = (actor.slot(), actor.generation());
        let selected_q2 = self.character_family == "q2";
        self.actor_audio.entry(key).or_insert_with(|| ActorAudio {
            actor: actor.clone(),
            model: if selected_q2 {
                self.character_model.clone()
            } else {
                "male".to_string()
            },
            underwater: None,
            chase: None,
            pain_time: 0,
        })
    }

    /// Bank handle (`private bank()` in TS): the resolver owns
    /// the per-content bank; the cache records the first visit.
    fn bank(&mut self, content: &str) {
        self.banks.insert(content.to_string());
    }

    /// Models the sound cache (`private sound()` in TS):
    /// `sound/` prefix stripped, sexed models for `*` paths,
    /// first-load wins with a one-time warning per path.
    fn load_sound(
        &mut self,
        content: &str,
        path: &str,
        family: &str,
        actor: Option<&ActorId>,
        selected_model: Option<&str>,
    ) -> Option<LoadedSound> {
        let path = path.strip_prefix("sound/").unwrap_or(path).to_string();
        let model = selected_model
            .map(|value| value.to_string())
            .unwrap_or_else(|| {
                if family == "q2" {
                    actor
                        .map(|id| self.actor(id).model.clone())
                        .unwrap_or_else(|| "male".to_string())
                } else {
                    self.character_model.clone()
                }
            });
        let key = format!(
            "{content}/{family}/{path}/{}",
            if path.starts_with('*') {
                model.clone()
            } else {
                String::new()
            }
        );
        if let Some(cached) = self.sounds.get(&key) {
            return cached.clone();
        }
        self.bank(content);
        let loaded = self.resolver.resolve(content, &path, family, &model);
        if loaded.is_none() {
            let warn_key = format!("{content}/{path}");
            if !self.warned.contains(&warn_key) {
                self.warned.insert(warn_key);
                let text = format!("Sound unavailable: {content}/{path}\n");
                self.resolver.warn(&text);
            }
        }
        self.sounds.insert(key, loaded.clone());
        loaded
    }

    /// `preloadSound` (`audio.ts`).
    pub fn preload_sound(&mut self, content: &str, path: &str, selected_model: Option<&str>) {
        let family = if content == self.audio_content {
            self.audio_family.clone()
        } else if content == self.character_content {
            self.character_family.clone()
        } else {
            "q3".to_string()
        };
        let _ = self.load_sound(content, path, &family, None, selected_model);
    }

    /// `preloadCharacterFootsteps` (`audio.ts`): Q3 only.
    /// Walks `Q3_FOOTSTEP_PATHS`, warming the selected
    /// footsteps kind (`q3Footsteps` in TS) plus `metal` and
    /// `splash`, four variants each.
    pub fn preload_character_footsteps(&mut self) {
        if self.character_family != "q3" {
            return;
        }
        let content = self.character_content.clone();
        let selected = self
            .footsteps
            .get(&content)
            .cloned()
            .unwrap_or_else(|| self.q3_footstep_kind.clone());
        for (kind, stem) in Q3_FOOTSTEP_PATHS {
            if *kind == selected.as_str() || *kind == "metal" || *kind == "splash" {
                for index in 1..=4 {
                    let path = format!("player/footsteps/{stem}{index}.wav");
                    let _ = self.load_sound(&content, &path, "q3", None, None);
                }
            }
        }
    }

    /// `playHaptics` gate (`audio.ts`): actor sounds in a seat
    /// while haptics are bound. The tactile load itself stays
    /// host-bound; the gate is the orchestration contract.
    pub fn play_haptics(&self, actor: Option<&ActorId>, audience: &AudioAudience) -> bool {
        if !self.haptics_bound {
            return false;
        }
        matches!(
            (actor, audience),
            (Some(_), AudioAudience::World | AudioAudience::Seat(_))
        )
    }

    /// `play` (`audio.ts`): owner-revision gate, then one-shot
    /// dispatch with the `fixed`/`local`/`actor` origin rule.
    #[allow(clippy::too_many_arguments)]
    fn play(
        &mut self,
        content: &str,
        family: &str,
        path: &str,
        actor: Option<ActorId>,
        origin: Option<Vec3>,
        channel: i64,
        volume: f64,
        attenuation: f64,
        delay_seconds: f64,
        audience: AudioAudience,
        owner: Option<PresentationOwner>,
    ) {
        let key = presentation_owner_key(owner.as_ref());
        let revision = *self.owner_revisions.get(&key).unwrap_or(&0);
        let Some(sound) = self.load_sound(content, path, family, actor.as_ref(), None) else {
            return;
        };
        if self.closed
            || self.retired_owners.contains(&key)
            || *self.owner_revisions.get(&key).unwrap_or(&0) != revision
        {
            return;
        }
        let _ = self.play_haptics(actor.as_ref(), &audience);
        let engine_origin = match origin {
            Some(position) => SoundOrigin::Fixed { position },
            None => match &actor {
                Some(id) => SoundOrigin::Actor { actor: id.clone() },
                None => SoundOrigin::Local,
            },
        };
        let request = PlaySound {
            owner: owner.map(|item| item.provider),
            sound,
            family: family.to_string(),
            actor,
            origin: engine_origin,
            audience,
            channel,
            volume,
            attenuation,
            delay_seconds,
        };
        let _ = self.engine.play(&request);
    }

    /// `playMusic` (`audio.ts`): owner gate, request staleness,
    /// Q2 playlist arm, then the music host `play`.
    pub fn play_music(
        &mut self,
        content: &MusicContent,
        track: &str,
        owner: Option<PresentationOwner>,
    ) {
        if let Some(item) = &owner {
            if self
                .retired_owners
                .contains(&presentation_owner_key(Some(item)))
            {
                return;
            }
        }
        self.music_request += 1;
        self.music_owner = owner.clone();
        let request = self.music_request;
        self.bank(&content.content);
        let source = MusicSource {
            content: content.content.clone(),
            family: content.family.clone(),
            edition: content.edition.clone(),
            campaign: content.campaign.clone(),
        };
        let shuffle = self.music_shuffle();
        let tracks = if content.family == "q2" {
            content.tracks.clone()
        } else {
            Vec::new()
        };
        if self.closed || request != self.music_request {
            return;
        }
        if let Some(item) = &owner {
            if self
                .retired_owners
                .contains(&presentation_owner_key(Some(item)))
            {
                return;
            }
        }
        let _ = self
            .music
            .play(source, track, content.has_fallback, Some((shuffle, tracks)));
    }

    fn music_shuffle(&self) -> bool {
        // `musicPreferences.musicShuffle` in TS.
        self.music_settings.music_shuffle
    }

    /// `playComponentMedia` (`audio.ts`).
    pub fn play_component_media(
        &mut self,
        content: &MusicContent,
        intro: &str,
        loan: &str,
        owner: PresentationOwner,
        active: bool,
    ) {
        let key = presentation_owner_key(Some(&owner));
        if self.closed || self.retired_owners.contains(&key) || !active {
            return;
        }
        self.music_request += 1;
        self.music_owner = Some(owner.clone());
        self.music.invalidate_pending();
        let request = self.music_request;
        if intro.is_empty() && loan.is_empty() {
            self.music.stop_playback(PlaybackReason::Source);
            return;
        }
        let current = !self.closed
            && request == self.music_request
            && !self.retired_owners.contains(&key)
            && active;
        if !current {
            return;
        }
        let source = MusicSource {
            content: content.content.clone(),
            family: content.family.clone(),
            edition: content.edition.clone(),
            campaign: content.campaign.clone(),
        };
        let _ = self.music.play_tracks(source, intro, loan, true);
    }

    /// `startWorldMusic` (`audio.ts`): the worldspawn `music`
    /// (Q3) or `sounds` cue selects the track.
    pub fn start_world_music(&mut self) {
        let content = MusicContent {
            content: self.map_entities_content.clone(),
            family: self.map_family.clone(),
            edition: String::new(),
            campaign: String::new(),
            tracks: Vec::new(),
            has_fallback: false,
        };
        let track = world_music_track(
            self.world_music.as_deref(),
            self.world_sounds.as_deref(),
            &self.map_family,
            false,
        );
        self.play_music(&content, &track, None);
    }

    /// Worldspawn cues (`worldMusicTrack` inputs in TS).
    pub fn set_world_cues(&mut self, music: Option<String>, sounds: Option<String>) {
        self.world_music = music;
        self.world_sounds = sounds;
    }

    /// Set whether the Q3 session is team play
    /// (`q3TeamGame` in TS, for voice fallbacks).
    pub fn set_q3_team_game(&mut self, team_game: bool) {
        self.q3_team_game = team_game;
    }

    /// Whether the Q3 session is team play.
    pub fn q3_team_game(&self) -> bool {
        self.q3_team_game
    }

    /// Record a Q3 footsteps variant (`parsePlayerAnimationConfig`
    /// result in TS).
    pub fn set_q3_footsteps(&mut self, content: &str, kind: &str) {
        self.footsteps.insert(content.to_string(), kind.to_string());
        self.q3_footstep_kind = kind.to_string();
    }

    fn stop_loop(&mut self, actor: &ActorId, audience: &AudioAudience, owner: Option<String>) {
        let mut index = self.loops.len();
        while index > 0 {
            index -= 1;
            let same = {
                let entry = &self.loops[index];
                entry.actor.equals(actor)
                    && entry.loop_owner == owner
                    && (audience == &AudioAudience::World
                        || matches!((&entry.audience, audience), (AudioAudience::Seat(a), AudioAudience::Seat(b)) if a.equals(b)))
            };
            if same {
                self.loops.remove(index);
            }
        }
        self.engine.stop_loop(actor, audience, owner.as_deref());
    }

    fn chat(
        &mut self,
        content: &str,
        family: &str,
        target: Option<ActorId>,
        audience: &AudioAudience,
    ) {
        let listeners = self.listeners.clone();
        for listener in &listeners {
            if let AudioAudience::Seat(seat) = audience {
                if !listener.seat.equals(seat) {
                    continue;
                }
            }
            if let Some(target_id) = &target {
                if listener
                    .actor
                    .as_ref()
                    .is_some_and(|id| !id.equals(target_id))
                {
                    continue;
                }
            }
            let seat_audience = AudioAudience::Seat(listener.seat.clone());
            let path = if family == "q3" {
                "player/talk.wav"
            } else {
                "misc/talk.wav"
            };
            self.play(
                content,
                family,
                path,
                None,
                None,
                0,
                1.0,
                0.0,
                0.0,
                seat_audience,
                None,
            );
        }
    }

    /// Q3 character voice/container sounds
    /// (`characterSound` in TS).
    fn character_sound(
        &mut self,
        content: &str,
        actor: &ActorId,
        event: i64,
        parameter: i64,
        time_ms: i64,
        audience: AudioAudience,
    ) {
        let base = event & ev::ENTITY_MASK;
        let character_content = content.to_string();
        match base {
            ev::PAIN => {
                let pain_time = self.actor(actor).pain_time;
                // `((time - painTime) | 0) < 500` in TS: negative
                // deltas (time going backwards) also suppress.
                if ((time_ms - pain_time) as i32) < 500 {
                    return;
                }
                self.actor(actor).pain_time = time_ms;
                let health = parameter;
                let bucket = if health < 25 {
                    25
                } else if health < 50 {
                    50
                } else if health < 75 {
                    75
                } else {
                    100
                };
                let path = format!("*pain{bucket}_1.wav");
                self.play(
                    &character_content,
                    "q3",
                    &path,
                    Some(actor.clone()),
                    None,
                    3,
                    1.0,
                    1.0,
                    0.0,
                    audience,
                    None,
                );
            }
            ev::DEATH1 | ev::DEATH2 | ev::DEATH3 => {
                let index = base - ev::DEATH1 + 1;
                let path = format!("*death{index}.wav");
                self.play(
                    &character_content,
                    "q3",
                    &path,
                    Some(actor.clone()),
                    None,
                    3,
                    1.0,
                    1.0,
                    0.0,
                    audience,
                    None,
                );
            }
            ev::JUMP_PAD => {
                let origin = self.snapshot.as_ref().and_then(|snapshot| {
                    snapshot
                        .bodies
                        .iter()
                        .find(|body| body.actor.equals(actor))
                        .map(|body| body.origin)
                });
                if let Some(position) = origin {
                    self.play(
                        &character_content,
                        "q3",
                        "world/jumppad.wav",
                        None,
                        Some(position),
                        3,
                        1.0,
                        1.0,
                        0.0,
                        audience.clone(),
                        None,
                    );
                }
                self.play(
                    &character_content,
                    "q3",
                    "*jump1.wav",
                    Some(actor.clone()),
                    None,
                    3,
                    1.0,
                    1.0,
                    0.0,
                    audience,
                    None,
                );
            }
            ev::JUMP => {
                self.play(
                    &character_content,
                    "q3",
                    "*jump1.wav",
                    Some(actor.clone()),
                    None,
                    3,
                    1.0,
                    1.0,
                    0.0,
                    audience,
                    None,
                );
            }
            ev::TAUNT => {
                self.play(
                    &character_content,
                    "q3",
                    "*taunt.wav",
                    Some(actor.clone()),
                    None,
                    3,
                    1.0,
                    1.0,
                    0.0,
                    audience,
                    None,
                );
            }
            ev::FALL_SHORT => {
                self.play(
                    &character_content,
                    "q3",
                    "player/land1.wav",
                    Some(actor.clone()),
                    None,
                    0,
                    1.0,
                    1.0,
                    0.0,
                    audience,
                    None,
                );
            }
            ev::FALL_MEDIUM => {
                self.play(
                    &character_content,
                    "q3",
                    "*pain100_1.wav",
                    Some(actor.clone()),
                    None,
                    3,
                    1.0,
                    1.0,
                    0.0,
                    audience,
                    None,
                );
            }
            ev::FALL_FAR => {
                self.actor(actor).pain_time = time_ms;
                self.play(
                    &character_content,
                    "q3",
                    "*fall1.wav",
                    Some(actor.clone()),
                    None,
                    0,
                    1.0,
                    1.0,
                    0.0,
                    audience,
                    None,
                );
            }
            ev::WATER_TOUCH => {
                self.play(
                    &character_content,
                    "q3",
                    "player/watr_in.wav",
                    Some(actor.clone()),
                    None,
                    0,
                    1.0,
                    1.0,
                    0.0,
                    audience,
                    None,
                );
            }
            ev::WATER_LEAVE => {
                self.play(
                    &character_content,
                    "q3",
                    "player/watr_out.wav",
                    Some(actor.clone()),
                    None,
                    0,
                    1.0,
                    1.0,
                    0.0,
                    audience,
                    None,
                );
            }
            ev::WATER_UNDER => {
                self.play(
                    &character_content,
                    "q3",
                    "player/watr_un.wav",
                    Some(actor.clone()),
                    None,
                    0,
                    1.0,
                    1.0,
                    0.0,
                    audience,
                    None,
                );
            }
            ev::WATER_CLEAR => {
                self.play(
                    &character_content,
                    "q3",
                    "*gasp.wav",
                    Some(actor.clone()),
                    None,
                    0,
                    1.0,
                    1.0,
                    0.0,
                    audience,
                    None,
                );
            }
            ev::FOOTSTEP | ev::FOOTSTEP_METAL | ev::FOOTSPLASH | ev::FOOTWADE | ev::SWIM => {
                let kind = if base == ev::FOOTSTEP {
                    self.footsteps
                        .get(&character_content)
                        .cloned()
                        .unwrap_or_else(|| self.q3_footstep_kind.clone())
                } else if base == ev::FOOTSTEP_METAL {
                    "metal".to_string()
                } else {
                    "splash".to_string()
                };
                let name = if kind == "normal" {
                    "step"
                } else if kind == "metal" {
                    "clank"
                } else {
                    kind.as_str()
                };
                let index = (self.rand() & 3) + 1;
                let path = format!("player/footsteps/{name}{index}.wav");
                self.play(
                    &character_content,
                    "q3",
                    &path,
                    Some(actor.clone()),
                    None,
                    5,
                    1.0,
                    1.0,
                    0.0,
                    audience,
                    None,
                );
            }
            ev::PLAYER_TELEPORT_IN => {
                self.play(
                    &character_content,
                    "q3",
                    "world/telein.wav",
                    Some(actor.clone()),
                    None,
                    0,
                    1.0,
                    1.0,
                    0.0,
                    audience,
                    None,
                );
            }
            ev::PLAYER_TELEPORT_OUT => {
                self.play(
                    &character_content,
                    "q3",
                    "world/teleout.wav",
                    Some(actor.clone()),
                    None,
                    0,
                    1.0,
                    1.0,
                    0.0,
                    audience,
                    None,
                );
            }
            ev::GIB_PLAYER => {
                self.play(
                    &character_content,
                    "q3",
                    "player/gibsplt1.wav",
                    Some(actor.clone()),
                    None,
                    5,
                    1.0,
                    1.0,
                    0.0,
                    audience,
                    None,
                );
            }
            ev::ITEM_POP | ev::ITEM_RESPAWN => {
                self.play(
                    &character_content,
                    "q3",
                    "items/respawn1.wav",
                    Some(actor.clone()),
                    None,
                    0,
                    1.0,
                    1.0,
                    0.0,
                    audience,
                    None,
                );
            }
            ev::CHANGE_WEAPON => {
                self.play(
                    &character_content,
                    "q3",
                    "weapons/change.wav",
                    Some(actor.clone()),
                    None,
                    0,
                    1.0,
                    1.0,
                    0.0,
                    audience,
                    None,
                );
            }
            ev::STOPLOOPINGSOUND => {
                self.stop_loop(actor, &audience, None);
            }
            _ => {}
        }
    }

    /// Arm a Q2 loop (`loop === "start"` in `audio.ts`).
    fn start_q2_loop(
        &mut self,
        content: &str,
        path: &str,
        actor: &ActorId,
        origin: Vec3,
        audience: AudioAudience,
        volume: f64,
        attenuation: f64,
        loop_owner: Option<String>,
        presentation_owner: Option<PresentationOwner>,
    ) {
        let Some(sound) = self.load_sound(content, path, "q2", Some(actor), None) else {
            return;
        };
        self.stop_loop(actor, &audience, loop_owner.clone());
        let _ = self.engine.update_actor(actor, origin);
        self.loops.push(LoopEntry {
            presentation_owner,
            sound,
            family: "q2".to_string(),
            actor: actor.clone(),
            loop_owner,
            audience,
            volume,
            attenuation,
        });
    }

    /// `receive` (`audio.ts`): owner lifecycle first, then the
    /// per-kind routing with the revision gate.
    pub fn receive(&mut self, events: &[PresEvent], audience: &AudioAudience, music: bool) {
        for source in events {
            if let PresEvent::Owner {
                owner,
                kind,
                sequence,
            } = source
            {
                let key = presentation_owner_key(Some(owner));
                if *kind == OwnerKind::Retired {
                    self.retired_owners.insert(key.clone());
                }
                self.owner_revisions.insert(key, *sequence);
                if *kind == OwnerKind::Refreshed {
                    if same_presentation_owner(self.music_owner.as_ref(), owner) {
                        self.music_request += 1;
                        self.music.invalidate_pending();
                    }
                    continue;
                }
                let mut index = self.statics.len();
                while index > 0 {
                    index -= 1;
                    let same = self.statics[index]
                        .owner
                        .as_ref()
                        .is_some_and(|item| same_presentation_owner(Some(item), owner));
                    if same {
                        let entry = self.statics.remove(index);
                        for seat in &entry.seats {
                            let _ = self.engine.remove_static_sound(seat, entry.key);
                        }
                    }
                }
                let retiring: Vec<(ActorId, AudioAudience, Option<String>)> = self
                    .loops
                    .iter()
                    .filter(|entry| {
                        entry
                            .presentation_owner
                            .as_ref()
                            .is_some_and(|item| same_presentation_owner(Some(item), owner))
                    })
                    .map(|entry| {
                        (
                            entry.actor.clone(),
                            entry.audience.clone(),
                            entry.loop_owner.clone(),
                        )
                    })
                    .collect();
                for (actor, loop_audience, loop_owner) in retiring {
                    self.stop_loop(&actor, &loop_audience, loop_owner);
                }
                if same_presentation_owner(self.music_owner.as_ref(), owner) {
                    self.music_request += 1;
                    self.music_owner = None;
                    self.music.stop_playback(PlaybackReason::Source);
                    if music {
                        self.start_world_music();
                    }
                }
                if same_presentation_owner(self.pause_owner.as_ref(), owner) {
                    self.pause_owner = None;
                    if music {
                        let _ = self.music.cd_command(&["resume"]);
                    }
                }
                continue;
            }
            let key = presentation_owner_key(source.owner());
            let revision = *self.owner_revisions.get(&key).unwrap_or(&0);
            let current = !self.closed
                && !self.retired_owners.contains(&key)
                && *self.owner_revisions.get(&key).unwrap_or(&0) == revision;
            if !current {
                continue;
            }
            match source {
                PresEvent::Music {
                    owner,
                    content,
                    track,
                    paused,
                } => {
                    if !music {
                        continue;
                    }
                    if let Some(paused) = paused {
                        self.pause_owner = owner.clone();
                        let command = if *paused { "pause" } else { "resume" };
                        let _ = self.music.cd_command(&[command]);
                    } else {
                        let descriptor = MusicContent {
                            content: content.clone(),
                            family: String::new(),
                            edition: String::new(),
                            campaign: String::new(),
                            tracks: Vec::new(),
                            has_fallback: false,
                        };
                        // Family is resolved by the host's
                        // content catalog; the descriptor carries
                        // the content id the bank resolves to.
                        let descriptor = if descriptor.family.is_empty() {
                            MusicContent {
                                content: content.clone(),
                                family: self.map_family.clone(),
                                edition: String::new(),
                                campaign: String::new(),
                                tracks: Vec::new(),
                                has_fallback: false,
                            }
                        } else {
                            descriptor
                        };
                        self.play_music(&descriptor, track, owner.clone());
                    }
                }
                PresEvent::Q1Sound {
                    owner,
                    content,
                    path,
                    actor,
                    origin,
                    channel,
                    channel_number,
                    volume,
                    attenuation,
                } => {
                    let channel_id = channel_number.unwrap_or_else(|| q1_sound_channel(channel));
                    self.play(
                        content,
                        "q1",
                        path,
                        actor.clone(),
                        *origin,
                        channel_id,
                        *volume,
                        *attenuation,
                        0.0,
                        audience.clone(),
                        owner.clone(),
                    );
                }
                PresEvent::Q1StopSound { actor, channel, .. } => {
                    if channel == "replace-actor" {
                        // TS throws "NetQuake stop sound requires a
                        // nonnegative channel" here (`sourceSoundChannel`
                        // returns `replace-actor` for channel -1);
                        // `receive` is infallible by design, so the
                        // host surfaces the same text via the warn seam.
                        self.resolver
                            .warn("NetQuake stop sound requires a nonnegative channel\n");
                        continue;
                    }
                    let number = q1_sound_channel(channel);
                    self.engine.stop_sound(actor, Some(number), audience);
                }
                PresEvent::Q1Ambient {
                    owner,
                    content,
                    path,
                    origin,
                    volume,
                    attenuation,
                } => {
                    let key = presentation_owner_key(owner.as_ref());
                    let revision = *self.owner_revisions.get(&key).unwrap_or(&0);
                    if let Some(sound) = self.load_sound(content, path, "q1", None, None) {
                        if !self.closed
                            && !self.retired_owners.contains(&key)
                            && *self.owner_revisions.get(&key).unwrap_or(&0) == revision
                        {
                            self.statics.push(StaticAudio {
                                key: self.next_static_key,
                                owner: owner.clone(),
                                audience: audience.clone(),
                                sound,
                                origin: *origin,
                                volume: (volume * 255.0) as i64,
                                attenuation: (attenuation * 64.0) as i64,
                                seats: Vec::new(),
                            });
                            self.next_static_key += 1;
                        }
                    }
                }
                PresEvent::Q1Finale {
                    owner,
                    content,
                    track,
                } => {
                    if !music {
                        continue;
                    }
                    let descriptor = MusicContent {
                        content: content.clone(),
                        family: "q1".to_string(),
                        edition: String::new(),
                        campaign: String::new(),
                        tracks: Vec::new(),
                        has_fallback: false,
                    };
                    self.play_music(&descriptor, &track.to_string(), owner.clone());
                }
                PresEvent::Q2Sound {
                    owner,
                    content,
                    path,
                    actor,
                    origin,
                    channel,
                    volume,
                    attenuation,
                    loop_mode,
                    loop_owner,
                } => {
                    if loop_mode.as_deref() == Some("stop") {
                        if let Some(id) = actor {
                            self.stop_loop(id, audience, loop_owner.clone());
                        }
                    } else if loop_mode.as_deref() == Some("start") {
                        if let Some(id) = actor {
                            let position = origin.unwrap_or(ZERO_VEC3);
                            self.start_q2_loop(
                                content,
                                path,
                                id,
                                position,
                                audience.clone(),
                                *volume,
                                *attenuation,
                                loop_owner.clone(),
                                owner.clone(),
                            );
                        }
                    } else {
                        let live = actor.as_ref().is_some_and(|id| {
                            self.snapshot.as_ref().is_some_and(|snapshot| {
                                snapshot.actors.iter().any(|item| item.equals(id))
                            })
                        });
                        self.play(
                            content,
                            "q2",
                            path,
                            actor.clone(),
                            if live { None } else { *origin },
                            *channel,
                            *volume,
                            *attenuation,
                            0.0,
                            audience.clone(),
                            owner.clone(),
                        );
                    }
                }
                PresEvent::Q2Music {
                    owner,
                    content,
                    track,
                } => {
                    if !music {
                        continue;
                    }
                    let descriptor = MusicContent {
                        content: content.clone(),
                        family: "q2".to_string(),
                        edition: String::new(),
                        campaign: String::new(),
                        tracks: Vec::new(),
                        has_fallback: false,
                    };
                    self.play_music(&descriptor, track, owner.clone());
                }
                PresEvent::Q2MonsterMuzzle {
                    owner,
                    content,
                    flash,
                    actor,
                    rerelease,
                } => {
                    let sounds = crate::app_audio_music_host::q2_monster_muzzle_sounds_host(
                        *flash,
                        self.rand(),
                        *rerelease,
                    );
                    let Some(entries) = sounds else {
                        self.resolver.warn(&format!(
                            "Unresolved Quake II monster muzzle sound {flash}\n"
                        ));
                        continue;
                    };
                    for entry in entries {
                        self.play(
                            content,
                            "q2",
                            &entry.path,
                            Some(actor.clone()),
                            None,
                            entry.channel,
                            entry.volume,
                            entry.attenuation as f64,
                            entry.delay_seconds,
                            audience.clone(),
                            owner.clone(),
                        );
                    }
                }
                PresEvent::Q2EntityEvent {
                    owner,
                    content,
                    event,
                    actor,
                } => {
                    if let Some(entry) =
                        crate::app_audio_music_host::q2_entity_sound_host(*event, self.rand())
                    {
                        self.play(
                            content,
                            "q2",
                            &entry.path,
                            Some(actor.clone()),
                            None,
                            entry.channel,
                            entry.volume,
                            entry.attenuation as f64,
                            0.0,
                            audience.clone(),
                            owner.clone(),
                        );
                    }
                }
                PresEvent::Q2Chat { content, actor, .. } => {
                    let audience_ref = audience.clone();
                    self.chat(content, "q2", actor.clone(), &audience_ref);
                }
                PresEvent::Q2Userinfo {
                    actor, skin, name, ..
                } => {
                    let model = skin.split('/').next().unwrap_or("").to_string();
                    let model = if model.is_empty() {
                        "male".to_string()
                    } else {
                        model
                    };
                    self.actor(actor).model = model;
                    if name.is_empty() {
                        self.stop_loop(actor, audience, None);
                    }
                }
                PresEvent::Q2View {
                    actor, underwater, ..
                } => {
                    self.actor(actor).underwater = Some(*underwater);
                }
                PresEvent::Q2Chase { actor, target, .. } => {
                    self.actor(actor).chase = target.clone();
                }
                PresEvent::Q2Muzzle {
                    owner,
                    content,
                    flash,
                    silenced,
                    actor,
                    rerelease,
                } => {
                    let entries = crate::app_audio_music_host::q2_muzzle_sounds_host(
                        *flash,
                        *silenced,
                        self.rand(),
                        *rerelease,
                    );
                    for entry in entries {
                        self.play(
                            content,
                            "q2",
                            &entry.path,
                            Some(actor.clone()),
                            None,
                            entry.channel,
                            entry.volume,
                            entry.attenuation as f64,
                            entry.delay_seconds,
                            audience.clone(),
                            owner.clone(),
                        );
                    }
                }
                PresEvent::Q2MissionObjective {
                    content,
                    actor,
                    talk_sound,
                    ..
                } => {
                    if *talk_sound {
                        let audience_ref = audience.clone();
                        self.chat(content, "q2", actor.clone(), &audience_ref);
                    }
                }
                PresEvent::Q3Character {
                    content,
                    actor,
                    event,
                    parameter,
                    time_ms,
                    ..
                } => {
                    self.character_sound(
                        content,
                        actor,
                        *event,
                        *parameter,
                        *time_ms,
                        audience.clone(),
                    );
                }
                PresEvent::Owner { .. } => {}
            }
        }
    }

    /// `command` (`audio.ts`): the `ApplicationAudioCommand`
    /// dispatch. Returns false for unknown commands.
    pub fn command(&mut self, request: &ApplicationAudioCommand) -> Result<bool, String> {
        self.command_inner(request, None)
    }

    /// `command` with a per-request print override (`request.print`
    /// in TS, `request.print ?? this.print`): console output is
    /// appended to `request.print` instead of [`SoundResolver::warn`].
    /// Initial `request.print` content is preserved (appended).
    pub fn command_with_print(
        &mut self,
        request: &mut ApplicationAudioCommand,
    ) -> Result<bool, String> {
        let mut captured = request.print.take().unwrap_or_default();
        let result = self.command_inner(request, Some(&mut captured));
        request.print = Some(captured);
        result
    }

    fn emit_print(&mut self, print: &mut Option<&mut String>, text: &str) {
        if let Some(sink) = print.as_deref_mut() {
            sink.push_str(text);
        } else {
            self.resolver.warn(text);
        }
    }

    fn command_inner(
        &mut self,
        request: &ApplicationAudioCommand,
        mut print: Option<&mut String>,
    ) -> Result<bool, String> {
        if !APPLICATION_AUDIO_COMMANDS.contains(&request.name.as_str()) {
            return Ok(false);
        }
        if self.closed {
            return Err("Sound system is closed".to_string());
        }
        match request.name.as_str() {
            "snd_restart" => {
                self.restart_output()?;
                Ok(true)
            }
            "music" => {
                self.music_owner = None;
                self.music_request += 1;
                self.music.invalidate_pending();
                let args: Vec<&str> = request.args.iter().map(|arg| arg.as_str()).collect();
                let output = self.music.music_command(&args);
                // Host prints flow through the per-request sink
                // (`print` in TS) or the resolver seam.
                if !output.is_empty() {
                    self.emit_print(&mut print, &output);
                }
                Ok(true)
            }
            "cd" => {
                let sub = request
                    .args
                    .first()
                    .map(|arg| arg.to_ascii_lowercase())
                    .unwrap_or_default();
                if ["play", "loop", "stop", "off", "reset"].contains(&sub.as_str()) {
                    self.music_owner = None;
                    self.music_request += 1;
                    self.music.invalidate_pending();
                }
                if ["pause", "resume"].contains(&sub.as_str()) {
                    self.pause_owner = None;
                }
                let args: Vec<&str> = request.args.iter().map(|arg| arg.as_str()).collect();
                let output = self.music.cd_command(&args);
                if !output.is_empty() {
                    self.emit_print(&mut print, &output);
                }
                Ok(true)
            }
            "soundinfo" | "s_info" => {
                let mut out = String::new();
                out.push_str(&format!("Sound output: {}\n", self.engine.output_state()));
                if let Some(config) = self.engine.output_configuration() {
                    let device = config
                        .device_name
                        .clone()
                        .unwrap_or_else(|| "system default".to_string());
                    out.push_str(&format!("SDL device: {device}\n"));
                    out.push_str(&format!(
                        "{} Hz, {} {}, {}-bit PCM; buffer {} frames\n",
                        config.sample_rate,
                        config.channels,
                        if config.channels == 1 {
                            "channel"
                        } else {
                            "channels"
                        },
                        config.sample_bits,
                        config.buffer_frames,
                    ));
                    out.push_str(&format!(
                        "{} queued frames, maximum {}; mixed clock {}\n",
                        self.engine.queued_frames(),
                        config.maximum_queued_frames,
                        self.engine.sample_clock(),
                    ));
                }
                out.push_str(&format!(
                    "Effects volume {}; music volume {}; listeners {}\n",
                    soundinfo_volume(self.effects_volume()),
                    soundinfo_volume(self.music_volume()),
                    self.listeners.len(),
                ));
                self.emit_print(&mut print, &out);
                Ok(true)
            }
            "soundlist" | "s_list" => {
                let mut assets: Vec<LoadedSound> = Vec::new();
                let mut seen: HashSet<String> = HashSet::new();
                // Settled cache misses print `unavailable: <key>`
                // (`Promise.allSettled` in TS).
                let mut missing: Vec<String> = self
                    .sounds
                    .iter()
                    .filter(|&(_key, value)| value.is_none())
                    .map(|(key, _value)| key.clone())
                    .collect();
                missing.sort();
                for key in &missing {
                    self.emit_print(&mut print, &format!("unavailable: {key}\n"));
                }
                for sound in self.sounds.values().flatten() {
                    if seen.insert(sound.resource.clone()) {
                        assets.push(sound.clone());
                    }
                }
                for (path, sound) in &request.registrations {
                    match sound {
                        Some(asset) => {
                            if seen.insert(asset.resource.clone()) {
                                assets.push(asset.clone());
                            }
                        }
                        None => {
                            self.emit_print(&mut print, &format!("unavailable: {path}\n"));
                        }
                    }
                }
                assets.sort_by(|left, right| left.name.cmp(&right.name));
                let mut out = String::new();
                // The `LoadedSound` seam carries no PCM payload
                // (the bank decodes behind the resolver), so the
                // per-sound PCM statistics TS prints are not
                // available here; the list reports identities.
                for asset in &assets {
                    out.push_str(&format!("{} [{}]\n", asset.name, asset.resource));
                }
                out.push_str(&format!(
                    "Decoded PCM storage: {} registered resources\n",
                    assets.len()
                ));
                self.emit_print(&mut print, &out);
                Ok(true)
            }
            "stopsound" | "s_stop" => {
                self.music.stop_playback(PlaybackReason::Manual);
                self.engine.stop_all();
                self.statics.clear();
                self.loops.clear();
                reset_ring(&mut self.ui_sounds, &mut self.ui_sounds_cursor);
                reset_ring(&mut self.effect_sounds, &mut self.effect_sounds_cursor);
                reset_ring(&mut self.cgame_frames, &mut self.cgame_frames_cursor);
                Ok(true)
            }
            "play" => {
                if request.args.is_empty() {
                    return Err("Usage: play <sound> [sound ...]".to_string());
                }
                let listener = self
                    .listeners
                    .iter()
                    .find(|value| {
                        request
                            .seat
                            .as_ref()
                            .is_none_or(|seat| value.seat.equals(seat))
                    })
                    .cloned();
                let Some(listener) = listener else {
                    return Err("Sound playback requires a local listener".to_string());
                };
                let content = self.audio_content.clone();
                let family = self.audio_family.clone();
                for argument in &request.args {
                    let path = if argument.contains('.') {
                        argument.clone()
                    } else {
                        format!("{argument}.wav")
                    };
                    let Some(sound) =
                        self.load_sound(&content, &path, &family, listener.actor.as_ref(), None)
                    else {
                        return Err(format!("Sound unavailable: {content}/{path}"));
                    };
                    if self.closed {
                        return Err("Sound system closed during sound loading".to_string());
                    }
                    let channel = if family == "q3" { 6 } else { 0 };
                    let request = PlaySound {
                        owner: None,
                        sound,
                        family: family.clone(),
                        actor: None,
                        origin: SoundOrigin::Local,
                        audience: AudioAudience::Seat(listener.seat.clone()),
                        channel,
                        volume: 1.0,
                        attenuation: 0.0,
                        delay_seconds: 0.0,
                    };
                    let _ = self.engine.play(&request);
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn merged_snapshot(&self, world: &Snapshot, batches: &[SeatBatch]) -> Snapshot {
        if batches.is_empty() {
            return world.clone();
        }
        let mut merged = world.clone();
        // `uniqueByActor` keeps first occurrence; the headless
        // merge mirrors the TS flatMap+dedup over every batch.
        let mut actors = Vec::new();
        let mut bodies = Vec::new();
        let flat_actors: Vec<ActorId> = {
            let mut flat = world.actors.clone();
            for batch in batches {
                flat.extend(batch.snapshot.actors.iter().cloned());
            }
            flat
        };
        let kept = unique_by_actor(&flat_actors, |id| (id.slot(), id.generation()));
        for index in kept {
            actors.push(flat_actors[index].clone());
        }
        let flat_bodies: Vec<SnapshotBody> = {
            let mut flat = world.bodies.clone();
            for batch in batches {
                flat.extend(batch.snapshot.bodies.iter().cloned());
            }
            flat
        };
        let kept_bodies = unique_by_actor(&flat_bodies, |body| {
            (body.actor.slot(), body.actor.generation())
        });
        for index in kept_bodies {
            bodies.push(flat_bodies[index].clone());
        }
        merged.actors = actors;
        merged.bodies = bodies;
        merged
    }

    /// `frame` (`audio.ts`): the per-frame orchestration order.
    pub fn frame(
        &mut self,
        snapshot: &Snapshot,
        listeners: &[AudioListener],
        events: &[PresEvent],
        frame_started_ms: f64,
        batches: &[SeatBatch],
    ) -> Result<(), String> {
        self.seat_scenes = batches.iter().map(|batch| batch.seat.clone()).collect();
        self.sync_geometry(Some(if self.geometry_enabled { 1.0 } else { 0.0 }));
        self.engine.set_effects_volume(self.effects_volume());
        let _ = self.music.set_volume(self.music_volume());
        self.snapshot = Some(self.merged_snapshot(snapshot, batches));
        self.listeners = listeners.to_vec();
        let current = self.snapshot.clone().expect("merged snapshot above");
        for body in &current.bodies {
            let _ = self.engine.update_actor(&body.actor, body.origin);
        }
        self.engine.retire_absent_actors(
            &current
                .bodies
                .iter()
                .map(|body| body.actor.clone())
                .collect::<Vec<_>>(),
        )?;
        self.engine.set_listeners(listeners)?;
        let mut depth = self.environment_seats.len();
        while depth > 0 {
            depth -= 1;
            if !listeners
                .iter()
                .any(|listener| listener.seat.equals(&self.environment_seats[depth]))
            {
                self.environment_seats.remove(depth);
            }
        }
        if self.environment_prepared {
            let seats: Vec<SeatId> = listeners
                .iter()
                .map(|listener| listener.seat.clone())
                .collect();
            for seat in seats {
                if !self.environment_seats.iter().any(|item| item.equals(&seat)) {
                    self.engine.set_environment(&seat)?;
                    self.environment_seats.push(seat);
                }
            }
        }
        self.engine.begin_loop_frame();
        let ui_sounds = take_ring(&mut self.ui_sounds, &mut self.ui_sounds_cursor);
        for (seat, sound) in ui_sounds {
            let content = self.audio_content.clone();
            let family = self.audio_family.clone();
            let path = menu_sound_path(&family, &sound);
            if let Some(asset) = self.load_sound(&content, &path, &family, None, None) {
                let request = PlaySound {
                    owner: None,
                    sound: asset,
                    family,
                    actor: None,
                    origin: SoundOrigin::Local,
                    audience: AudioAudience::Seat(seat),
                    channel: 0,
                    volume: 1.0,
                    attenuation: 0.0,
                    delay_seconds: 0.0,
                };
                let _ = self.engine.play(&request);
            }
        }
        let world_audience = AudioAudience::World;
        self.receive(events, &world_audience, true);
        for batch in batches {
            let audience = AudioAudience::Seat(batch.seat.clone());
            self.receive(&batch.events, &audience, batch.music);
        }
        let effect_sounds = take_ring(&mut self.effect_sounds, &mut self.effect_sounds_cursor);
        let mut batched: Vec<(EffectSound, AudioAudience)> = effect_sounds
            .into_iter()
            .map(|sound| (sound, AudioAudience::World))
            .collect();
        for batch in batches {
            for sound in &batch.effect_sounds {
                batched.push((sound.clone(), AudioAudience::Seat(batch.seat.clone())));
            }
        }
        for (sound, audience) in batched {
            let family = sound.family.clone();
            match sound.playback {
                EffectPlayback::Once => {
                    self.play(
                        &sound.content,
                        &family,
                        &sound.path,
                        None,
                        Some(sound.origin),
                        sound.channel,
                        sound.volume,
                        1.0,
                        0.0,
                        audience,
                        None,
                    );
                }
                EffectPlayback::Actor { actor } => {
                    self.play(
                        &sound.content,
                        &family,
                        &sound.path,
                        Some(actor),
                        None,
                        sound.channel,
                        sound.volume,
                        1.0,
                        0.0,
                        audience,
                        None,
                    );
                }
                EffectPlayback::FixedLoop { actor, velocity } => {
                    if let Some(asset) =
                        self.load_sound(&sound.content, &sound.path, &family, Some(&actor), None)
                    {
                        let request = LoopSound {
                            owner: None,
                            sound: asset,
                            family,
                            actor,
                            origin: SoundOrigin::Fixed {
                                position: sound.origin,
                            },
                            audience,
                            volume: sound.volume,
                            attenuation: 1.0,
                            velocity,
                            frame_number: current.frame,
                        };
                        let _ = self.engine.start_loop(&request);
                    }
                }
            }
        }
        if self.closed {
            return Ok(());
        }
        let with_underwater: Vec<AudioListener> = listeners
            .iter()
            .map(|listener| {
                let Some(actor) = &listener.actor else {
                    return listener.clone();
                };
                let (underwater, chase) = {
                    let state = self.actor(actor);
                    (state.underwater, state.chase.clone())
                };
                // The chased actor's state replaces the seat
                // actor's own; either may defer to the listener.
                let followed = match &chase {
                    Some(id) => self.actor(id).underwater,
                    None => underwater,
                };
                AudioListener {
                    seat: listener.seat.clone(),
                    actor: listener.actor.clone(),
                    origin: listener.origin,
                    axis: listener.axis.clone(),
                    gain: listener.gain,
                    underwater: followed.unwrap_or(listener.underwater),
                }
            })
            .collect();
        self.engine.set_listeners(&with_underwater)?;
        let loops = self.loops.clone();
        for entry in loops {
            if !self
                .snapshot
                .as_ref()
                .is_some_and(|value| value.actors.iter().any(|id| id.equals(&entry.actor)))
            {
                self.stop_loop(&entry.actor, &entry.audience, entry.loop_owner.clone());
                continue;
            }
            let request = LoopSound {
                owner: entry.loop_owner.clone(),
                sound: entry.sound.clone(),
                family: entry.family.clone(),
                actor: entry.actor.clone(),
                origin: SoundOrigin::Actor {
                    actor: entry.actor.clone(),
                },
                audience: entry.audience.clone(),
                volume: entry.volume,
                attenuation: entry.attenuation,
                velocity: ZERO_VEC3,
                frame_number: current.frame,
            };
            let _ = self.engine.start_loop(&request);
        }
        let seat_audiences = self.listeners.clone();
        for index in 0..self.statics.len() {
            self.statics[index].seats.retain(|seat| {
                seat_audiences
                    .iter()
                    .any(|listener| listener.seat.equals(seat))
            });
            let sound = self.statics[index].clone();
            for listener in &seat_audiences {
                let matches = match &sound.audience {
                    AudioAudience::World => true,
                    AudioAudience::Seat(seat) => seat.equals(&listener.seat),
                };
                if matches
                    && !self.statics[index]
                        .seats
                        .iter()
                        .any(|seat| seat.equals(&listener.seat))
                {
                    self.engine.add_static_sound(
                        &listener.seat,
                        &sound.sound,
                        sound.origin,
                        sound.volume,
                        sound.attenuation,
                        sound.key,
                    )?;
                    self.statics[index].seats.push(listener.seat.clone());
                }
            }
        }
        if self.q1_bsp {
            let map_content = self.map_entities_content.clone();
            let water = self.load_sound(&map_content, "ambience/water1.wav", "q1", None, None);
            let wind = self.load_sound(&map_content, "ambience/wind2.wav", "q1", None, None);
            if let (Some(water), Some(wind)) = (water, wind) {
                let seconds = if current.elapsed_is_ms {
                    current.elapsed_ms / 1000.0
                } else {
                    current.elapsed_ms
                };
                for listener in listeners {
                    let _ = self.engine.update_ambient(
                        &listener.seat,
                        &[water.clone(), wind.clone()],
                        &current.ambient,
                        seconds,
                    );
                }
            }
        }
        let cgame_frames = take_ring(&mut self.cgame_frames, &mut self.cgame_frames_cursor);
        for frame in cgame_frames {
            if !listeners
                .iter()
                .any(|listener| listener.seat.equals(&frame.seat))
            {
                continue;
            }
            for operation in frame.operations {
                match operation {
                    CgameOp::Play { sound } => {
                        let _ = self.play_haptics(sound.actor.as_ref(), &sound.audience);
                        let _ = self.engine.play(&sound);
                    }
                    CgameOp::Loop { sound } => {
                        let _ = self.engine.start_loop(&sound);
                    }
                    CgameOp::Position { actor, origin } => {
                        self.engine.update_q3_seat_actor(
                            &frame.seat,
                            &actor,
                            origin,
                            frame.owner.clone(),
                        );
                    }
                    CgameOp::ClearLoops { kill_all } => {
                        self.engine
                            .clear_q3_seat_loops(&frame.seat, kill_all, frame.owner.clone());
                    }
                    CgameOp::StopLoop { actor } => {
                        self.engine
                            .stop_q3_seat_loop(&frame.seat, &actor, frame.owner.clone());
                    }
                    CgameOp::ReleaseOwner => {
                        let Some(owner) = frame.owner.clone() else {
                            return Err(
                                "Component audio retirement requires its source owner".to_string()
                            );
                        };
                        self.engine.release_q3_seat_owner(&frame.seat, owner);
                    }
                }
            }
        }
        self.engine.end_loop_frame()?;
        let _ = self
            .music
            .update_automatic(self.music_shuffle(), 0, false, false);
        self.engine.update_music();
        let _ = self.engine.pump(None, frame_started_ms);
        let _ = self.defer_output;
        Ok(())
    }

    /// `resetRound` (`audio.ts`).
    pub fn reset_round(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("Application audio closed".to_string());
        }
        self.music.stop_playback(PlaybackReason::Source);
        self.engine.reset_round()?;
        self.actor_audio.clear();
        self.loops.clear();
        self.statics.clear();
        reset_ring(&mut self.ui_sounds, &mut self.ui_sounds_cursor);
        reset_ring(&mut self.effect_sounds, &mut self.effect_sounds_cursor);
        reset_ring(&mut self.cgame_frames, &mut self.cgame_frames_cursor);
        self.listeners.clear();
        self.seat_scenes.clear();
        self.snapshot = None;
        self.environment_seats.clear();
        Ok(())
    }

    /// `close` (`audio.ts`). Idempotent.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.engine.set_geometry_transmission(false);
        self.geometry_enabled = false;
        self.music.stop();
        self.engine.close();
        self.banks.clear();
        self.sounds.clear();
        self.footsteps.clear();
        self.actor_audio.clear();
        self.loops.clear();
        self.statics.clear();
        reset_ring(&mut self.ui_sounds, &mut self.ui_sounds_cursor);
        reset_ring(&mut self.effect_sounds, &mut self.effect_sounds_cursor);
        reset_ring(&mut self.cgame_frames, &mut self.cgame_frames_cursor);
        self.listeners.clear();
        self.seat_scenes.clear();
        self.snapshot = None;
    }
}
