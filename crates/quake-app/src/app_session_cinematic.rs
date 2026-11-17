// SPDX-License-Identifier: GPL-2.0-or-later
//! Fullscreen cinematic session.
//!
//! Live port of `src/app/bootstrap/campaign-cinematic.ts`
//! (`CampaignCinematic`, `ScreenCinematicRequest`,
//! `ScreenCinematicCaptions`) over the existing request-path kernels in
//! `scores` (`cinematic_name`, `cinematic_path_dir`,
//! `cinematic_extension`, `cinematic_format`, `cinematic_parts_valid`).
//!
//! Host remainders are trait seams with fail-closed errors: mounted-file
//! lookup, image allocation, the PCM mixer lane, captions, and the byte
//! decoders (`CinematicPlayback` over `quake-formats`) stay with their
//! owners. This module owns the live state machine (prepared/active/
//! closed), the pause clock, input skipping, frame dispatch (including
//! the draw-upload completion and live PCM block/reset/pause routing),
//! the seat timeline handed to captions, and the checkpoint
//! capture/restore round-trip (full `readAudio` validation, eager
//! pending-PCM `outputRate` validation, structured `readResource`
//! identity comparison against the seam's resource-id string).
//!
//! Remaining host-side: deep pending-PCM field validation beyond
//! `outputRate` happens in the audio seam's `restore_stream` (TS
//! constructs a throwaway `RawAudioStream`); the allocated image handle
//! is not threaded into the player factory (TS builds
//! `FullscreenCinematic` around it); byte-format validation/dimensions
//! stay with the factory/dimensions closures.

use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::Value;

use quake_contracts::identity::SeatId;
use quake_persistence::recipe::read_resource;
use quake_persistence::save_value::SaveReader;

use crate::scores::{cinematic_extension, cinematic_format, cinematic_name, cinematic_path_dir};

static NEXT_CINEMATIC: AtomicU64 = AtomicU64::new(0);

fn next_lane() -> String {
    let id = NEXT_CINEMATIC.fetch_add(1, Ordering::Relaxed) + 1;
    format!("campaign-cinematic:{id}")
}

/// `ScreenCinematicRequest` in TS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenCinematicRequest {
    pub name: String,
    pub loop_flag: bool,
    pub hold: bool,
    pub silent: bool,
}

/// Mounted cinematic resource (`ResolvedResourceReference` + bytes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CinematicResource {
    pub reference: String,
    pub bytes: Vec<u8>,
}

/// Mounts seam (`MountedContent.open` in TS).
pub trait CinematicMounts {
    fn open(&mut self, path: &str) -> Result<Option<CinematicResource>, String>;
}

/// Renderer seam (`NativeRenderer.execute` + window drawableSize).
pub trait CinematicRenderer {
    fn drawable_size(&self) -> (u64, u64);
    fn execute(&mut self, sequence: u64, commands: &[String]);
}

/// Image allocation seam (`ApplicationAssets.images` in TS).
pub trait CinematicImages {
    fn owner(&self) -> String;
    fn allocate(&mut self, width: u64, height: u64, resource: &str) -> Result<String, String>;
}

/// PCM mixer seam (`CinematicMixer` + engine `stopAll`/`pump` in TS).
pub trait CinematicAudio {
    fn stop_all(&mut self);
    fn pump(&mut self);
    fn supports_stream_checkpoint(&self) -> bool {
        true
    }
    fn restore_stream(&mut self, lane: &str, checkpoint: Option<&Value>) -> Result<(), String> {
        let _ = (lane, checkpoint);
        Ok(())
    }
    fn capture_stream(&mut self, lane: &str) -> Result<Value, String> {
        let _ = lane;
        Err("Cinematic mixer cannot checkpoint its owned PCM lane".to_string())
    }
    fn push_audio_block(&mut self, lane: &str, block: &Value) -> Result<(), String> {
        let _ = (lane, block);
        Ok(())
    }
    /// `onAudioReset` -> `stopStream` in TS.
    fn reset_stream(&mut self, lane: &str) -> Result<(), String> {
        let _ = lane;
        Ok(())
    }
    /// `onAudioPause` -> `pauseStream` in TS.
    fn pause_stream(&mut self, lane: &str, paused: bool) -> Result<(), String> {
        let _ = (lane, paused);
        Ok(())
    }
}

/// Captions seam (`ScreenCinematicCaptions` in TS).
pub trait CinematicCaptions {
    fn prepare(&mut self, path: &str) -> Result<(), String>;
    fn commands(&mut self, timeline: &CinematicTimeline, viewport: (u64, u64)) -> Vec<String>;
}

/// Playback seam over `CinematicPlayback`/`FullscreenCinematic` in TS.
pub trait CinematicPlayer {
    fn status(&self) -> CinematicStatus;
    fn pause(&mut self, paused: bool);
    fn skip(&mut self);
    fn playback_time_ms(&self) -> f64;
    fn prepare(&mut self, width: u64, height: u64, mode: &str) -> CinematicDraw;
    /// `CinematicPlayback.timeline` in TS. The default derives the
    /// no-frame form (source time tracks elapsed); hosts override with
    /// the current frame's loop/source-time.
    fn timeline(&self) -> CinematicTimeline {
        CinematicTimeline {
            source: String::new(),
            source_time_ms: self.playback_time_ms(),
            elapsed_ms: self.playback_time_ms(),
            loop_index: 0,
            status: self.status(),
        }
    }
    /// Completes the pending image upload of the last draw
    /// (`FullscreenCinematicDraw.complete` in TS).
    fn complete_draw(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn capture_checkpoint(&self) -> Value;
    /// `FullscreenCinematic.captureCheckpoint` in TS (`{focusPaused}`).
    fn capture_fullscreen_checkpoint(&self) -> Value {
        serde_json::json!({ "focusPaused": false })
    }
    fn restore_checkpoint(&mut self, value: &Value) -> Result<(), String>;
    fn close(&mut self) -> Option<String>;
}

/// Playback status (`CinematicStatus` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CinematicStatus {
    Playing,
    Paused,
    Held,
    Ended,
    Stopped,
}

/// `CinematicTimeline` in TS (`media/types.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct CinematicTimeline {
    pub source: String,
    pub source_time_ms: f64,
    pub elapsed_ms: f64,
    pub loop_index: i64,
    pub status: CinematicStatus,
}

/// One live audio callback emitted while preparing a draw (TS
/// `onAudio`/`onAudioReset`/`onAudioPause` during `playback.tick()`).
#[derive(Clone, Debug, PartialEq)]
pub enum CinematicAudioEvent {
    Block(Value),
    Reset,
    Pause(bool),
}

/// One prepared draw (`FullscreenCinematic.prepare` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct CinematicDraw {
    pub blank: bool,
    pub commands: Vec<String>,
    /// Audio callbacks fired by the tick inside `prepare`, in order.
    pub audio_events: Vec<CinematicAudioEvent>,
    /// Whether the draw carries a pending image upload to complete
    /// after execution (TS `draw.complete()` -> `upload?.complete()`).
    pub has_upload: bool,
}

/// The constructed movie side: byte decoders and `FullscreenCinematic`
/// image wiring stay host-side; the host receives validated bytes.
pub struct CinematicPrepared {
    pub format: String,
    pub bytes: Vec<u8>,
    pub resource_reference: String,
    /// Resolved resource path (TS `path`, the playback source id).
    pub path: String,
    /// Owning seat (TS playback target `{kind:"seat", seat}`).
    pub seat: SeatId,
    pub width: u64,
    pub height: u64,
    pub clock_ms: f64,
    /// Saved playback checkpoint (TS `saved.playback`); the factory
    /// carries it into the `CinematicPlayback` constructor.
    pub saved_playback: Option<Value>,
    /// Saved `FullscreenCinematic` checkpoint (TS
    /// `movie.restoreCheckpoint`); the factory applies it to the movie.
    pub saved_fullscreen: Option<Value>,
}

pub type CinematicPlayerFactory<P> = Box<dyn FnOnce(CinematicPrepared) -> Result<P, String>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CinematicState {
    Prepared,
    Active,
    Closed,
}

/// `CampaignCinematic` in TS: one fullscreen owner serves campaign,
/// remote-server and standalone movie requests.
pub struct CampaignCinematic<R, A, Au, P, Cp>
where
    R: CinematicRenderer,
    A: CinematicImages,
    Au: CinematicAudio,
    P: CinematicPlayer,
    Cp: CinematicCaptions,
{
    request: ScreenCinematicRequest,
    path: String,
    resource_reference: String,
    seat: SeatId,
    lane: String,
    state: CinematicState,
    clock_ms: f64,
    ready: bool,
    audio_started: bool,
    initial_audio: Vec<Value>,
    pending_pcm: Option<Value>,
    restored: bool,
    renderer: R,
    images: A,
    audio: Au,
    player: P,
    captions: Option<Cp>,
    current: Box<dyn Fn() -> bool + Send>,
    image_handle: String,
}

/// Resolve the resource path for a request (`prepareOwned` in TS).
pub fn resolve_cinematic_path(request: &ScreenCinematicRequest) -> Result<String, String> {
    let selected = cinematic_name(&request.name);
    if selected.starts_with('/')
        || selected.contains('\\')
        || selected.contains('\0')
        || selected
            .split('/')
            .any(|part| part.is_empty() || part == ".." || part == ".")
    {
        return Err("Invalid cinematic resource path".to_string());
    }
    Ok(cinematic_path_dir(&selected))
}

/// `readAudio` in TS: every `CinematicAudio` field is validated, not
/// just the sample payload.
fn validate_audio_block(value: &Value) -> Result<Value, String> {
    let record = value
        .as_object()
        .ok_or_else(|| "expected a PCM block record".to_string())?;
    let signed = record
        .get("signed")
        .and_then(|field| field.as_bool())
        .ok_or_else(|| "expected signed boolean".to_string())?;
    let channels = record
        .get("channels")
        .and_then(|field| field.as_i64())
        .filter(|number| *number == 1 || *number == 2)
        .ok_or_else(|| "expected channels 1 or 2".to_string())?;
    let samples = record
        .get("samples")
        .and_then(|field| field.as_array())
        .ok_or_else(|| "expected a sample array".to_string())?;
    for sample in samples {
        let number = sample
            .as_i64()
            .ok_or_else(|| "expected integer samples".to_string())?;
        let (low, high) = if signed { (-32768, 32767) } else { (0, 255) };
        if !(low..=high).contains(&number) {
            return Err("PCM sample outside source width".to_string());
        }
    }
    if samples.len() % channels as usize != 0 {
        return Err("PCM samples are not complete frames".to_string());
    }
    let integer_at_least = |name: &str, minimum: i64| -> Result<(), String> {
        match record.get(name).and_then(|field| field.as_i64()) {
            Some(number) if number >= minimum => Ok(()),
            _ => Err(format!("expected {name} integer >= {minimum}")),
        }
    };
    let finite_field = |name: &str| -> Result<(), String> {
        match record.get(name).and_then(|field| field.as_f64()) {
            Some(number) if number.is_finite() => Ok(()),
            _ => Err(format!("expected finite {name}")),
        }
    };
    integer_at_least("sampleRate", 1)?;
    integer_at_least("sourceSample", 0)?;
    finite_field("sourceTime")?;
    finite_field("time")?;
    integer_at_least("loop", 0)?;
    if record
        .get("resetStream")
        .and_then(|field| field.as_bool())
        .is_none()
    {
        return Err("expected resetStream boolean".to_string());
    }
    Ok(value.clone())
}

impl<R, A, Au, P, Cp> CampaignCinematic<R, A, Au, P, Cp>
where
    R: CinematicRenderer,
    A: CinematicImages,
    Au: CinematicAudio,
    P: CinematicPlayer,
    Cp: CinematicCaptions,
{
    /// `CampaignCinematic.prepare` in TS.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare<M>(
        request: ScreenCinematicRequest,
        mounts: &mut M,
        images: A,
        audio: Au,
        renderer: R,
        seat: SeatId,
        current: Box<dyn Fn() -> bool + Send>,
        captions: Option<Cp>,
        dimensions: impl FnOnce(&str, &[u8], &str) -> Result<(u64, u64), String>,
        make_player: impl FnOnce(CinematicPrepared) -> Result<P, String>,
    ) -> Result<Self, String>
    where
        M: CinematicMounts,
    {
        Self::prepare_owned(
            request,
            mounts,
            images,
            audio,
            renderer,
            seat,
            current,
            captions,
            None,
            dimensions,
            make_player,
        )
    }

    /// `CampaignCinematic.restore` in TS.
    #[allow(clippy::too_many_arguments)]
    pub fn restore<M>(
        saved: &Value,
        mounts: &mut M,
        images: A,
        audio: Au,
        renderer: R,
        seat: SeatId,
        current: Box<dyn Fn() -> bool + Send>,
        captions: Option<Cp>,
        dimensions: impl FnOnce(&str, &[u8], &str) -> Result<(u64, u64), String>,
        make_player: impl FnOnce(CinematicPrepared) -> Result<P, String>,
    ) -> Result<Self, String>
    where
        M: CinematicMounts,
    {
        let reader = SaveReader::with_path(saved, "campaign-cinematic");
        reader
            .field("version")
            .and_then(|field| field.literal_i64(1))
            .map_err(|error| error.message.clone())?;
        let saved_request = reader
            .field("request")
            .map_err(|error| error.message.clone())?;
        let request = ScreenCinematicRequest {
            name: saved_request
                .field("name")
                .and_then(|field| field.string())
                .map_err(|error| error.message.clone())?,
            loop_flag: saved_request
                .field("loop")
                .and_then(|field| field.boolean())
                .map_err(|error| error.message.clone())?,
            hold: saved_request
                .field("hold")
                .and_then(|field| field.boolean())
                .map_err(|error| error.message.clone())?,
            silent: saved_request
                .field("silent")
                .and_then(|field| field.boolean())
                .map_err(|error| error.message.clone())?,
        };
        Self::prepare_owned(
            request,
            mounts,
            images,
            audio,
            renderer,
            seat,
            current,
            captions,
            Some(saved),
            dimensions,
            make_player,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_owned<M>(
        request: ScreenCinematicRequest,
        mounts: &mut M,
        mut images: A,
        audio: Au,
        renderer: R,
        seat: SeatId,
        current: Box<dyn Fn() -> bool + Send>,
        captions: Option<Cp>,
        saved: Option<&Value>,
        dimensions: impl FnOnce(&str, &[u8], &str) -> Result<(u64, u64), String>,
        make_player: impl FnOnce(CinematicPrepared) -> Result<P, String>,
    ) -> Result<Self, String>
    where
        M: CinematicMounts,
    {
        if !current() {
            return Err("Cinematic preparation belongs to a retired request".to_string());
        }
        let mut path = resolve_cinematic_path(&request)?;
        let mut resource = mounts.open(&path).map_err(|error| error)?;
        if !current() {
            return Err("Cinematic preparation belongs to a retired request".to_string());
        }
        if resource.is_none() && path.to_lowercase().ends_with(".cin") {
            path = format!("{}.ogv", &path[..path.len() - 4]);
            resource = mounts.open(&path).map_err(|error| error)?;
            if !current() {
                return Err("Cinematic preparation belongs to a retired request".to_string());
            }
        }
        let Some(resource) = resource else {
            return Err(format!("Missing campaign cinematic: {path}"));
        };
        // TS compares the saved resource before the format check.
        if let Some(value) = saved {
            let reader = SaveReader::with_path(value, "campaign-cinematic");
            if resource_reference_of(&reader)? != resource.reference {
                return Err("cinematic resource changed".to_string());
            }
        }
        let extension = cinematic_extension(&path);
        if !cinematic_format(&extension) {
            return Err(format!("Unsupported cinematic format: {extension}"));
        }
        // `fullscreen` checkpoint for the factory (TS restores it after
        // the movie is built); `playback` flows through the factory.
        let (saved_playback, saved_fullscreen) = match saved {
            None => (None, None),
            Some(value) => {
                let reader = SaveReader::with_path(value, "campaign-cinematic");
                let playback = reader
                    .field("playback")
                    .ok()
                    .and_then(|field| field.raw().cloned());
                let fullscreen = reader
                    .field("fullscreen")
                    .ok()
                    .and_then(|field| field.raw().cloned());
                (playback, fullscreen)
            }
        };
        let (clock_ms, initial_audio, audio_started, pending_pcm) = match saved {
            None => (0.0, Vec::new(), false, None),
            Some(value) => {
                let reader = SaveReader::with_path(value, "campaign-cinematic");
                let clock = reader
                    .field("clock")
                    .and_then(|field| field.finite())
                    .map_err(|error| error.message.clone())?;
                let audio_started = reader
                    .field("audioStarted")
                    .and_then(|field| field.boolean())
                    .map_err(|error| error.message.clone())?;
                let blocks = reader
                    .field("initialAudio")
                    .map_err(|error| error.message.clone())?;
                let mut initial = Vec::new();
                for block in blocks
                    .raw()
                    .and_then(|value| value.as_array())
                    .ok_or_else(|| "expected initialAudio array".to_string())?
                {
                    initial.push(validate_audio_block(block)?);
                }
                let pcm = reader
                    .field("pcm")
                    .ok()
                    .and_then(|field| field.raw().cloned())
                    .filter(|value| !value.is_null());
                (clock, initial, audio_started, pcm)
            }
        };
        // TS eagerly validates the pending PCM lane by restoring it
        // into a throwaway `RawAudioStream` keyed by its `outputRate`;
        // the rate read is ported here, deep field validation stays
        // with the audio seam's `restore_stream`.
        if let Some(pcm) = &pending_pcm {
            SaveReader::with_path(pcm, "campaign-cinematic.pcm")
                .field("outputRate")
                .and_then(|field| field.integer(1))
                .map_err(|error| error.message.clone())?;
        }
        if clock_ms < 0.0 || !clock_ms.is_finite() {
            return Err("Negative cinematic clock".to_string());
        }
        if saved.is_some() && !audio.supports_stream_checkpoint() {
            return Err("Cinematic mixer cannot restore its owned PCM lane".to_string());
        }
        let (width, height) = dimensions(&extension, &resource.bytes, &path)?;
        let prepared = CinematicPrepared {
            format: extension.clone(),
            bytes: resource.bytes.clone(),
            resource_reference: resource.reference.clone(),
            path: path.clone(),
            seat: seat.clone(),
            width,
            height,
            clock_ms,
            saved_playback,
            saved_fullscreen,
        };
        let mut player = make_player(prepared)?;
        let mut owned_captions = captions;
        // TS `try { captions.prepare; assertCurrent; allocate; movie;
        // restoreCheckpoint } catch { playback.close(); throw }`.
        let assembled = (|| -> Result<String, String> {
            if let Some(captions) = owned_captions.as_mut() {
                captions_prepare(captions, &path)?;
            }
            if !current() {
                return Err("Cinematic preparation belongs to a retired request".to_string());
            }
            let handle = images.allocate(width, height, &resource.reference)?;
            if let Some(value) = saved {
                let reader = SaveReader::with_path(value, "campaign-cinematic");
                if let Ok(field) = reader.field("fullscreen") {
                    if let Some(raw) = field.raw() {
                        player.restore_checkpoint(raw)?;
                    }
                }
            }
            Ok(handle)
        })();
        let image_handle = match assembled {
            Ok(handle) => handle,
            Err(error) => {
                let _ = player.close();
                return Err(error);
            }
        };
        Ok(Self {
            request: request.clone(),
            path: path.clone(),
            resource_reference: resource.reference.clone(),
            seat,
            lane: next_lane(),
            state: CinematicState::Prepared,
            clock_ms,
            ready: false,
            audio_started,
            initial_audio,
            pending_pcm,
            restored: saved.is_some(),
            renderer,
            images,
            audio,
            player,
            captions: owned_captions,
            current,
            image_handle,
        })
    }

    fn is_live(&self) -> bool {
        self.state != CinematicState::Closed && (self.current)()
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn lane(&self) -> &str {
        &self.lane
    }

    pub fn clock_ms(&self) -> f64 {
        self.clock_ms
    }

    pub fn image_handle(&self) -> &str {
        &self.image_handle
    }

    pub fn seat(&self) -> &SeatId {
        &self.seat
    }

    /// `get timeline` in TS: the shared cinematic clock is the
    /// elapsed source; the player supplies frame loop/source-time.
    pub fn timeline(&self) -> CinematicTimeline {
        let mut timeline = self.player.timeline();
        if timeline.source.is_empty() {
            timeline.source = self.path.clone();
        }
        timeline.elapsed_ms = self.clock_ms;
        timeline
    }

    /// `captureCheckpoint` in TS.
    pub fn capture_checkpoint(&mut self) -> Result<Value, String> {
        if !self.is_live() {
            return Err("Cinematic checkpoint belongs to a retired request".to_string());
        }
        // TS throws when the mixer has no capture at all, even before
        // the lane starts; only a started lane is captured live,
        // otherwise the restored pending PCM round-trips unchanged.
        if !self.audio.supports_stream_checkpoint() {
            return Err("Cinematic mixer cannot checkpoint its owned PCM lane".to_string());
        }
        let pcm = if self.ready {
            self.audio.capture_stream(&self.lane)?
        } else {
            self.pending_pcm.clone().unwrap_or(Value::Null)
        };
        Ok(serde_json::json!({
            "version": 1,
            "request": {
                "name": self.request.name,
                "loop": self.request.loop_flag,
                "hold": self.request.hold,
                "silent": self.request.silent,
            },
            "resource": self.resource_reference,
            "clock": self.clock_ms,
            "audioStarted": self.ready || self.audio_started,
            "playback": self.player.capture_checkpoint(),
            "fullscreen": self.player.capture_fullscreen_checkpoint(),
            "initialAudio": self.initial_audio,
            "pcm": pcm,
        }))
    }

    /// `activate` in TS.
    pub fn activate(&mut self) -> Result<(), String> {
        if !self.is_live() {
            return Err("Cinematic activation belongs to a retired request".to_string());
        }
        if self.state == CinematicState::Active {
            return Ok(());
        }
        self.state = CinematicState::Active;
        if self.player.status() != CinematicStatus::Ended
            && self.player.status() != CinematicStatus::Stopped
        {
            self.start_audio()?;
        }
        Ok(())
    }

    fn start_audio(&mut self) -> Result<(), String> {
        if !self.audio_started {
            self.audio.stop_all();
        }
        if self.restored {
            self.audio
                .restore_stream(&self.lane, self.pending_pcm.as_ref())?;
        }
        self.ready = true;
        for block in std::mem::take(&mut self.initial_audio) {
            self.audio.push_audio_block(&self.lane, &block)?;
        }
        if self.player.status() == CinematicStatus::Paused {
            self.audio.pause_stream(&self.lane, true)?;
        }
        Ok(())
    }

    /// `status` in TS.
    pub fn status(&self) -> CinematicStatus {
        if !self.is_live() {
            return CinematicStatus::Stopped;
        }
        self.player.status()
    }

    pub fn pause(&mut self, paused: bool) {
        if self.state != CinematicState::Closed && (self.current)() {
            self.player.pause(paused);
        }
    }

    pub fn skip(&mut self) {
        if self.state != CinematicState::Closed && (self.current)() {
            self.player.skip();
        }
    }

    /// `input` in TS: any down press skips past one second of playback;
    /// a held still image skips past one second of clock.
    pub fn input(&mut self, event: &quake_contracts::ui::SeatInputEventKind) -> bool {
        let down = match event {
            quake_contracts::ui::SeatInputEventKind::Key {
                down: true,
                repeat: false,
                ..
            } => true,
            quake_contracts::ui::SeatInputEventKind::MouseButton { down: true, .. } => true,
            quake_contracts::ui::SeatInputEventKind::ControllerButton { down: true, .. } => true,
            _ => false,
        };
        if down && self.player.playback_time_ms() > 1000.0 {
            self.skip();
        } else if down && self.status() == CinematicStatus::Held && self.clock_ms > 1000.0 {
            self.skip();
        }
        true
    }

    /// `frame` in TS: advance the clock, prepare and (outside console/
    /// menu) execute the draw, pump audio, report ended.
    pub fn frame(
        &mut self,
        elapsed_ms: f64,
        sequence: u64,
        console_open: bool,
        menu_open: bool,
    ) -> Result<bool, String> {
        if self.state != CinematicState::Active || !(self.current)() {
            return Err("Fullscreen cinematic is not the active request".to_string());
        }
        if !elapsed_ms.is_finite() || elapsed_ms < 0.0 {
            return Err("Invalid cinematic frame interval".to_string());
        }
        self.clock_ms += elapsed_ms;
        let (w, h) = self.renderer.drawable_size();
        let mode = if console_open {
            "console"
        } else if menu_open {
            "menu"
        } else {
            "game"
        };
        let mut draw = self.player.prepare(w, h, mode);
        // TS audio callbacks fire inside `prepare`'s tick: before the
        // lane is ready, blocks accumulate for `start_audio` and
        // reset/pause are dropped; once ready they hit the mixer.
        for event in std::mem::take(&mut draw.audio_events) {
            match event {
                CinematicAudioEvent::Block(block) => {
                    if self.ready {
                        self.audio.push_audio_block(&self.lane, &block)?;
                    } else {
                        self.initial_audio.push(block);
                    }
                }
                CinematicAudioEvent::Reset => {
                    if self.ready {
                        self.audio.reset_stream(&self.lane)?;
                    }
                }
                CinematicAudioEvent::Pause(paused) => {
                    if self.ready {
                        self.audio.pause_stream(&self.lane, paused)?;
                    }
                }
            }
        }
        if !console_open && !menu_open {
            let mut commands = vec!["draw-buffer:back:clear".to_string()];
            commands.extend(draw.commands.iter().cloned());
            if !draw.blank {
                let timeline = self.timeline();
                if let Some(captions) = self.captions.as_mut() {
                    commands.extend(captions.commands(&timeline, (w, h)));
                }
            }
            commands.push("swap-buffers".to_string());
            self.renderer.execute(sequence, &commands);
            if draw.has_upload {
                self.player.complete_draw()?;
            }
        }
        self.audio.pump();
        Ok(self.status() == CinematicStatus::Ended)
    }

    /// `close` in TS.
    pub fn close(&mut self, sequence: u64) {
        if self.state == CinematicState::Closed {
            return;
        }
        self.state = CinematicState::Closed;
        if let Some(operation) = self.player.close() {
            let _ = self.images.owner();
            self.renderer
                .execute(sequence, &[format!("image-resource:{operation}")]);
        }
    }
}

fn captions_prepare<Cp: CinematicCaptions>(captions: &mut Cp, path: &str) -> Result<(), String> {
    captions.prepare(path)
}

/// Saved resource identity: TS writes the structured
/// `ResolvedResourceReference` and compares it deep-strict via
/// `readResource`; this seam's reference is its resource-id string, so
/// a structured saved value is validated by `read_resource` and
/// compared by id, and a bare string (this module's own captures)
/// compares directly.
fn resource_reference_of(reader: &SaveReader<'_>) -> Result<String, String> {
    let field = reader
        .field("resource")
        .map_err(|error| error.message.clone())?;
    if let Some(text) = field.raw().and_then(|value| value.as_str()) {
        return Ok(text.to_string());
    }
    Ok(read_resource(&field)
        .map_err(|error| error.message.clone())?
        .id)
}

#[cfg(test)]
mod tests_cinematic {
    use super::*;
    use quake_contracts::ui::SeatInputEventKind;

    struct Mounts {
        files: std::collections::HashMap<String, CinematicResource>,
    }

    impl CinematicMounts for Mounts {
        fn open(&mut self, path: &str) -> Result<Option<CinematicResource>, String> {
            Ok(self.files.get(path).cloned())
        }
    }

    struct Renderer {
        executed: Vec<Vec<String>>,
    }

    impl CinematicRenderer for Renderer {
        fn drawable_size(&self) -> (u64, u64) {
            (640, 480)
        }
        fn execute(&mut self, _sequence: u64, commands: &[String]) {
            self.executed.push(commands.to_vec());
        }
    }

    struct Images;

    impl CinematicImages for Images {
        fn owner(&self) -> String {
            "images".to_string()
        }
        fn allocate(&mut self, width: u64, height: u64, resource: &str) -> Result<String, String> {
            Ok(format!("img:{width}x{height}:{resource}"))
        }
    }

    struct Audio {
        pumps: usize,
        stopped: bool,
    }

    impl CinematicAudio for Audio {
        fn stop_all(&mut self) {
            self.stopped = true;
        }
        fn pump(&mut self) {
            self.pumps += 1;
        }
        fn capture_stream(&mut self, _lane: &str) -> Result<Value, String> {
            Ok(Value::Null)
        }
    }

    struct Player {
        status: CinematicStatus,
        time_ms: f64,
        skips: usize,
        closed: bool,
    }

    impl CinematicPlayer for Player {
        fn status(&self) -> CinematicStatus {
            self.status
        }
        fn pause(&mut self, _paused: bool) {}
        fn skip(&mut self) {
            self.skips += 1;
        }
        fn playback_time_ms(&self) -> f64 {
            self.time_ms
        }
        fn prepare(&mut self, _w: u64, _h: u64, _mode: &str) -> CinematicDraw {
            CinematicDraw {
                blank: false,
                commands: vec!["draw-image".to_string()],
                audio_events: Vec::new(),
                has_upload: false,
            }
        }
        fn capture_checkpoint(&self) -> Value {
            serde_json::json!({"clock": 0})
        }
        fn restore_checkpoint(&mut self, _value: &Value) -> Result<(), String> {
            Ok(())
        }
        fn close(&mut self) -> Option<String> {
            if self.closed {
                None
            } else {
                self.closed = true;
                Some("release".to_string())
            }
        }
    }

    struct Captions;

    impl CinematicCaptions for Captions {
        fn prepare(&mut self, _path: &str) -> Result<(), String> {
            Ok(())
        }
        fn commands(
            &mut self,
            _timeline: &CinematicTimeline,
            _viewport: (u64, u64),
        ) -> Vec<String> {
            vec!["caption".to_string()]
        }
    }

    fn request(name: &str) -> ScreenCinematicRequest {
        ScreenCinematicRequest {
            name: name.to_string(),
            loop_flag: false,
            hold: false,
            silent: false,
        }
    }

    fn prepare_with(
        req: ScreenCinematicRequest,
        files: std::collections::HashMap<String, CinematicResource>,
    ) -> Result<CampaignCinematic<Renderer, Images, Audio, Player, Captions>, String> {
        let mut mounts = Mounts { files };
        CampaignCinematic::prepare(
            req,
            &mut mounts,
            Images,
            Audio {
                pumps: 0,
                stopped: false,
            },
            Renderer {
                executed: Vec::new(),
            },
            quake_contracts::identity::create_identity_owner("cinematic-test").seat(0),
            Box::new(|| true),
            Some(Captions),
            |_format, _bytes, _path| Ok((320, 200)),
            |prepared: CinematicPrepared| {
                Ok(Player {
                    status: CinematicStatus::Playing,
                    time_ms: 0.0,
                    skips: 0,
                    closed: false,
                })
                .map(|player| {
                    let _ = (
                        prepared.width,
                        prepared.height,
                        prepared.saved_playback,
                        prepared.saved_fullscreen,
                    );
                    player
                })
            },
        )
    }

    #[test]
    fn path_and_missing_errors() {
        let req = ScreenCinematicRequest {
            name: "intro".to_string(),
            loop_flag: false,
            hold: false,
            silent: false,
        };
        assert_eq!(resolve_cinematic_path(&req).unwrap(), "video/intro.roq");
        let evil = request("../evil");
        assert_eq!(
            resolve_cinematic_path(&evil).unwrap_err(),
            "Invalid cinematic resource path"
        );
        let files = std::collections::HashMap::new();
        assert_eq!(
            prepare_with(request("nope"), files).err().unwrap(),
            "Missing campaign cinematic: video/nope.roq"
        );
    }

    #[test]
    fn activate_frame_close() {
        let mut files = std::collections::HashMap::new();
        files.insert(
            "video/intro.roq".to_string(),
            CinematicResource {
                reference: "ref-intro".to_string(),
                bytes: vec![1, 2, 3],
            },
        );
        let mut movie = prepare_with(request("intro"), files).unwrap();
        assert_eq!(movie.path(), "video/intro.roq");
        assert_eq!(
            movie.frame(16.0, 0, false, false).unwrap_err(),
            "Fullscreen cinematic is not the active request"
        );
        movie.activate().unwrap();
        movie.activate().unwrap();
        assert!(!movie.frame(16.0, 7, false, false).unwrap());
        assert!(movie.clock_ms() > 0.0);
        movie.close(9);
        movie.close(10);
        assert_eq!(movie.status(), CinematicStatus::Stopped);
    }

    #[test]
    fn input_skip_gate() {
        let mut files = std::collections::HashMap::new();
        files.insert(
            "video/intro.roq".to_string(),
            CinematicResource {
                reference: "ref-intro".to_string(),
                bytes: vec![1],
            },
        );
        let mut movie = prepare_with(request("intro"), files).unwrap();
        movie.activate().unwrap();
        let key = SeatInputEventKind::Key {
            code: 32,
            down: true,
            repeat: false,
        };
        movie.input(&key);
        assert_eq!(movie.player.skips, 0);
        movie.player.time_ms = 1500.0;
        movie.input(&key);
        assert_eq!(movie.player.skips, 1);
    }

    #[test]
    fn checkpoint_round_trip() {
        let mut files = std::collections::HashMap::new();
        files.insert(
            "video/intro.roq".to_string(),
            CinematicResource {
                reference: "ref-intro".to_string(),
                bytes: vec![7, 7],
            },
        );
        let mut movie = prepare_with(request("intro"), files.clone()).unwrap();
        movie.activate().unwrap();
        let saved = movie.capture_checkpoint().unwrap();
        assert_eq!(saved["version"], 1);
        assert_eq!(saved["resource"], "ref-intro");
        let mut mounts = Mounts { files };
        let restored = CampaignCinematic::restore(
            &saved,
            &mut mounts,
            Images,
            Audio {
                pumps: 0,
                stopped: false,
            },
            Renderer {
                executed: Vec::new(),
            },
            quake_contracts::identity::create_identity_owner("cinematic-test").seat(0),
            Box::new(|| true),
            Some(Captions),
            |_format, _bytes, _path| Ok((320, 200)),
            |_prepared: CinematicPrepared| {
                Ok(Player {
                    status: CinematicStatus::Playing,
                    time_ms: 0.0,
                    skips: 0,
                    closed: false,
                })
            },
        )
        .unwrap();
        assert_eq!(restored.path(), "video/intro.roq");
    }
}
