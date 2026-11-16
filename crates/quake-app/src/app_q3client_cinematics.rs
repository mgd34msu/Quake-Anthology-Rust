// NEEDS-LIB-REGISTRATION: pub mod app_q3client_cinematics; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client cinematics live layer.
//! Port of `src/app/bootstrap/q3-client/cinematics.ts`
//! (`ApplicationQ3Cinematics`) over `media/playback.ts`
//! (`CinematicPlayback`) and `media/audio.ts` (`CinematicMixer`):
//! 16-slot allocation, `playMode`/`playGuest` bit mapping,
//! `runGuest`/`stopGuest` status codes, decoder/mixer playback
//! state (tick/pause/skip/stop, loop/hold/ended, PCM lane
//! gain/sample checkpoints), and checkpoint version/slot
//! validation. Actual frame decoding and image allocation stay
//! host-bound; this module owns playback state, slot occupancy,
//! path/extension gating, decoder facts, mixer lanes, and
//! checkpoint facts over the existing `scores` cinematic record
//! layouts.

use std::collections::{HashMap, HashSet};

use crate::scores::{
    cinematic_extension, cinematic_format, cinematic_name, cinematic_parts_valid,
    cinematic_path_dir,
};

/// Maximum cinematic slots (`index >= 16`).
pub const MAX_CINEMATIC_SLOTS: usize = 16;

/// Supported cinematic extensions.
pub const SUPPORTED_EXTENSIONS: [&str; 4] = ["roq", "cin", "ogv", "pcx"];

/// Checkpoint version.
pub const CHECKPOINT_VERSION: i64 = 1;

/// Guest `playGuest` flags (bits 1/2/4/8/16).
pub const GUEST_SYSTEM: i32 = 1;
pub const GUEST_LOOP: i32 = 2;
pub const GUEST_HOLD: i32 = 4;
pub const GUEST_SILENT: i32 = 8;
pub const GUEST_SHADER: i32 = 16;

/// `runGuest` status codes.
pub mod guest_status {
    pub const HELD: i32 = 0;
    pub const PLAYING: i32 = 1;
    pub const STOPPED: i32 = 2;
    pub const LOOPED: i32 = 5;
}

/// Cinematic path resolution (`prepare` name mapping).
pub fn resolve_cinematic_name(path: &str) -> String {
    let selected = if path.contains('/') {
        path.to_string()
    } else {
        format!("video/{path}")
    };
    if selected.rfind('.').unwrap_or(0) > selected.rfind('/').unwrap_or(0) {
        selected
    } else {
        format!("{selected}.roq")
    }
}

/// Extension of a resolved name, lowercased.
pub fn cinematic_extension_of(name: &str) -> Option<String> {
    let extension = cinematic_extension(name);
    let lower = extension.to_ascii_lowercase();
    if SUPPORTED_EXTENSIONS.contains(&lower.as_str()) {
        Some(lower)
    } else {
        None
    }
}

/// Missing-cinematic gate: absent/unsupported/undecodable.
pub fn cinematic_prepare_error(name: &str, present: bool, bytes_len: usize) -> Option<String> {
    if !present || bytes_len == 0 {
        return Some(format!("Missing cinematic {name}"));
    }
    match cinematic_extension_of(name) {
        Some(_) => None,
        None => Some(format!(
            "Unsupported cinematic format: {}",
            cinematic_extension(name).to_ascii_lowercase()
        )),
    }
}

/// Cinematic mode (`Q3CinematicMode`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CinematicMode {
    pub loop_flag: bool,
    pub hold: bool,
    pub silent: bool,
    pub shader: bool,
}

impl CinematicMode {
    /// `play` defaults: loop, silent.
    pub fn play_default() -> Self {
        Self {
            loop_flag: true,
            hold: false,
            silent: true,
            shader: false,
        }
    }

    /// `playGuest` bit mapping.
    pub fn from_guest_bits(bits: i32) -> Self {
        Self {
            loop_flag: (bits & GUEST_LOOP) != 0,
            hold: (bits & GUEST_HOLD) != 0,
            silent: (bits & GUEST_SILENT) != 0,
            shader: (bits & GUEST_SHADER) != 0,
        }
    }
}

/// Slot occupancy for movies plus system cinematics.
#[derive(Clone, Debug, Default)]
pub struct CinematicSlots {
    movies: HashMap<usize, String>,
    systems: HashMap<usize, String>,
}

impl CinematicSlots {
    pub fn new() -> Self {
        Self::default()
    }

    /// `playMode`: first free slot, None when full.
    pub fn allocate(&self) -> Option<usize> {
        (0..MAX_CINEMATIC_SLOTS)
            .find(|index| !self.movies.contains_key(index) && !self.systems.contains_key(index))
    }

    pub fn insert_movie(&mut self, index: usize, path: &str) -> Result<(), String> {
        if index >= MAX_CINEMATIC_SLOTS {
            return Err("CIN_HandleForVideo: none free".to_string());
        }
        if self.movies.contains_key(&index) || self.systems.contains_key(&index) {
            return Err(format!("cinematic slot {index} occupied"));
        }
        self.movies.insert(index, path.to_string());
        Ok(())
    }

    pub fn insert_system(&mut self, index: usize, path: &str) -> Result<(), String> {
        if index >= MAX_CINEMATIC_SLOTS {
            return Err("CIN_HandleForVideo: none free".to_string());
        }
        self.systems.insert(index, path.to_string());
        Ok(())
    }

    /// `playGuest` dedup: existing path returns its handle.
    pub fn handle_for_path(&self, path: &str) -> Option<usize> {
        self.movies
            .iter()
            .find(|(_, movie)| *movie == path)
            .map(|(index, _)| *index)
    }

    pub fn stop(&mut self, index: usize) -> bool {
        self.movies.remove(&index).is_some() | self.systems.remove(&index).is_some()
    }

    pub fn len(&self) -> usize {
        self.movies.len() + self.systems.len()
    }

    /// Whether `index` holds a movie (`movies` leg in `runGuest`).
    pub fn is_movie(&self, index: usize) -> bool {
        self.movies.contains_key(&index)
    }

    /// Whether `index` holds a system cinematic (`systems` leg
    /// in `runGuest`).
    pub fn is_system(&self, index: usize) -> bool {
        self.systems.contains_key(&index)
    }

    /// Checkpoint slot validation: indices < 16, unique, sources present.
    /// Checks duplicate source paths (`duplicate cinematic source`)
    /// and that movie slot indices are unique and within range.
    pub fn validate_checkpoint(
        movies: &[(usize, &str)],
        sources: &HashSet<String>,
    ) -> Result<(), String> {
        let mut slots = HashSet::new();
        let mut paths = HashSet::new();
        for (index, path) in movies {
            if !paths.insert(path.to_string()) {
                return Err("duplicate cinematic source".to_string());
            }
            if *index >= MAX_CINEMATIC_SLOTS || !slots.insert(*index) || !sources.contains(*path) {
                return Err("invalid cinematic slot or source".to_string());
            }
        }
        Ok(())
    }

    /// Full owner validation including systems (`restoreCheckpoint`
    /// in `cinematics.ts`): movie and system slot indices share
    /// the 16-slot space and must be disjoint.
    pub fn validate_owner_checkpoint(
        movies: &[(usize, &str)],
        systems: &[(usize, &str)],
        sources: &HashSet<String>,
    ) -> Result<(), String> {
        let mut slots = HashSet::new();
        for (index, _) in movies.iter().chain(systems.iter()) {
            if *index >= MAX_CINEMATIC_SLOTS || !slots.insert(*index) {
                return Err("duplicate or invalid system cinematic slot".to_string());
            }
        }
        Self::validate_checkpoint(movies, sources)?;
        Ok(())
    }
}

/// `runGuest` for a system handle by status name.
pub fn guest_system_status(status: &str) -> i32 {
    match status {
        "held" => guest_status::HELD,
        "playing" | "paused" => guest_status::PLAYING,
        _ => guest_status::STOPPED,
    }
}

/// `runGuest` for movie playback status.
pub fn guest_movie_status(status: &str) -> i32 {
    match status {
        "playing" | "paused" => guest_status::PLAYING,
        "looped" => guest_status::LOOPED,
        "held" => guest_status::HELD,
        _ => guest_status::STOPPED,
    }
}

/// Name/dir/format record layouts over `scores` kernels.
pub fn cinematic_record(path: &str) -> (String, String, String) {
    let ext = cinematic_extension(path);
    (
        cinematic_path_dir(path),
        cinematic_name(path),
        format!("{:?}", cinematic_format(&ext)),
    )
}

/// Parts validation over `scores`.
pub fn cinematic_record_valid(path: &str) -> bool {
    cinematic_parts_valid(path)
}

/// Playback status (`CinematicStatus` in `media/types.ts` plus
/// the `"looped"` decoder status in `media/playback.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackStatus {
    Playing,
    Paused,
    Held,
    Ended,
    Stopped,
    Looped,
}

impl PlaybackStatus {
    /// Status name for the `guest_*_status` kernels.
    pub fn name(self) -> &'static str {
        match self {
            PlaybackStatus::Playing => "playing",
            PlaybackStatus::Paused => "paused",
            PlaybackStatus::Held => "held",
            PlaybackStatus::Ended => "ended",
            PlaybackStatus::Stopped => "stopped",
            PlaybackStatus::Looped => "looped",
        }
    }

    /// From a status name.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "playing" => Some(PlaybackStatus::Playing),
            "paused" => Some(PlaybackStatus::Paused),
            "held" => Some(PlaybackStatus::Held),
            "ended" => Some(PlaybackStatus::Ended),
            "stopped" => Some(PlaybackStatus::Stopped),
            "looped" => Some(PlaybackStatus::Looped),
            _ => None,
        }
    }
}

/// Decoder facts for one movie (`CinematicSource` + playback
/// decoder checkpoint in `media/playback.ts`): resolved path,
/// extension, prepared flag and decoded-frame count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecoderState {
    pub path: String,
    pub extension: String,
    pub prepared: bool,
    pub decoded_frames: u64,
}

impl DecoderState {
    /// Prepare a decoder (`prepare` leg): resolves the name,
    /// gates on the supported extension (`roq`/`cin`/`ogv`/`pcx`).
    pub fn prepare(path: &str) -> Result<Self, String> {
        let resolved = resolve_cinematic_name(path);
        let extension = cinematic_extension_of(&resolved)
            .ok_or_else(|| format!("Unsupported cinematic format: {}", cinematic_extension(&resolved).to_ascii_lowercase()))?;
        Ok(Self {
            path: resolved,
            extension,
            prepared: true,
            decoded_frames: 0,
        })
    }
}

/// One PCM mixer lane (`captureStreamCheckpoint` /
/// `restoreStreamCheckpoint` in `media/audio.ts`): gain, audience
/// seat and accumulated sample count for one movie slot.
#[derive(Clone, Debug, PartialEq)]
pub struct MixerLane {
    pub gain: f64,
    pub audience: String,
    pub samples: u64,
}

impl MixerLane {
    /// New lane for a mode (`silent` starts at gain 0, else 1).
    pub fn new(mode: &CinematicMode) -> Self {
        Self {
            gain: if mode.silent { 0.0 } else { 1.0 },
            audience: "seat".to_string(),
            samples: 0,
        }
    }
}

/// Playback state machine (`CinematicPlayback` in
/// `media/playback.ts`): status (`playing`/`paused`/`held`/
/// `ended`/`stopped` plus the `looped` decoder status), frame
/// revision, position and loop/hold behaviour over the existing
/// `CinematicMode` bit mapping. `tick` advances the clock,
/// loops or holds at the duration boundary, and ends otherwise.
/// The inner clock mirrors `PlaybackClock` in `media/playback.ts`:
/// `elapsed = max(0, (paused_at ?? wall) - start - paused_duration)`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaybackState {
    pub status: PlaybackStatus,
    pub decoder_status: PlaybackStatus,
    pub frame_index: u64,
    pub revision: u64,
    pub position_ms: i64,
    pub duration_ms: i64,
    pub loop_flag: bool,
    pub hold: bool,
    pub silent: bool,
    pub shader: bool,
    pub completed: bool,
    pub closed: bool,
    /// Clock start (first wall sample).
    pub start_ms: i64,
    /// Wall time when paused (freezes elapsed).
    pub paused_at_ms: Option<i64>,
    /// Accumulated paused wall duration.
    pub paused_duration_ms: i64,
    /// Loop wraps at the duration boundary (`timeline.loop`).
    pub loop_count: u64,
}

impl PlaybackState {
    /// New playing state for a mode and duration.
    pub fn new(mode: &CinematicMode, duration_ms: i64) -> Self {
        Self {
            status: PlaybackStatus::Playing,
            decoder_status: PlaybackStatus::Playing,
            frame_index: 0,
            revision: 0,
            position_ms: 0,
            duration_ms: duration_ms.max(0),
            loop_flag: mode.loop_flag,
            hold: mode.hold,
            silent: mode.silent,
            shader: mode.shader,
            completed: false,
            closed: false,
            start_ms: 0,
            paused_at_ms: None,
            paused_duration_ms: 0,
            loop_count: 0,
        }
    }

    /// Clock elapsed at wall `now_ms` (`PlaybackClock.sample`):
    /// `max(0, (paused_at ?? now) - start - paused_duration)`.
    /// Initializes `start_ms` on the first non-negative wall
    /// sample so a zero start never inverts the subtraction.
    pub fn elapsed_ms(&mut self, now_ms: i64) -> i64 {
        if self.start_ms == 0 && self.position_ms == 0 && self.frame_index == 0 {
            // First sample arms the start; a genuine wall 0 keeps start 0.
            if now_ms > 0 {
                self.start_ms = now_ms;
            }
        }
        let sampled = self.paused_at_ms.unwrap_or(now_ms);
        (sampled - self.start_ms - self.paused_duration_ms).max(0)
    }

    /// `playbackTimeMilliseconds` in `media/playback.ts` as a
    /// pure view over the stored position (already clock-based).
    pub fn playback_time_ms(&self) -> i64 {
        self.position_ms
    }

    /// `timeline` in `media/playback.ts`: elapsed, status, loop
    /// count and source time (headless source time == elapsed).
    pub fn timeline(&self) -> (i64, PlaybackStatus, u64, i64) {
        (self.position_ms, self.status, self.loop_count, self.position_ms)
    }

    /// `sourceStatus` in `media/playback.ts`: while playing the
    /// decoder status (which reports `looped` once), otherwise
    /// the playback status.
    pub fn source_status(&self) -> PlaybackStatus {
        if self.status == PlaybackStatus::Playing {
            self.decoder_status
        } else {
            self.status
        }
    }

    /// One tick at clock `now_ms`: advances the clock position,
    /// increments the frame revision while playing, and either
    /// loops (`looped`), holds (`held`) or ends (`ended`) at the
    /// duration boundary. Paused/held/ended/stopped states are
    /// stable (no advance). Position is the `PlaybackClock`
    /// elapsed (wall minus pauses), not the raw wall value.
    pub fn tick(&mut self, now_ms: i64) -> PlaybackStatus {
        if self.completed {
            return self.status;
        }
        if self.status != PlaybackStatus::Playing {
            return self.status;
        }
        // Arm the clock start on the first tick so elapsed is
        // relative rather than absolute wall time.
        if self.frame_index == 0 && self.start_ms == 0 && self.position_ms == 0 {
            if now_ms > 0 {
                self.start_ms = now_ms;
            }
        }
        let elapsed = self.elapsed_ms(now_ms);
        self.position_ms = elapsed;
        self.frame_index += 1;
        self.revision += 1;
        if self.duration_ms <= 0 {
            self.status = PlaybackStatus::Ended;
            self.decoder_status = PlaybackStatus::Ended;
            self.completed = true;
            self.paused_at_ms = Some(now_ms.max(0));
            return self.status;
        }
        if elapsed >= self.duration_ms {
            if self.loop_flag {
                let wraps = (elapsed / self.duration_ms.max(1)) as u64;
                self.loop_count += wraps;
                self.position_ms = elapsed % self.duration_ms;
                self.decoder_status = PlaybackStatus::Looped;
                // The next tick reports `playing` again until the
                // next wrap (TS `decoderStatus` stays `looped`
                // until the next decoder tick).
                return self.status;
            }
            if self.hold {
                self.status = PlaybackStatus::Held;
                self.decoder_status = PlaybackStatus::Held;
                self.position_ms = self.duration_ms;
                self.paused_at_ms = Some(now_ms.max(0));
            } else {
                self.status = PlaybackStatus::Ended;
                self.decoder_status = PlaybackStatus::Ended;
                self.completed = true;
                self.position_ms = self.duration_ms;
                self.paused_at_ms = Some(now_ms.max(0));
            }
        } else {
            self.decoder_status = PlaybackStatus::Playing;
        }
        self.status
    }

    /// `runGuest` code for this playback at `now_ms`
    /// (`runGuest` movie leg over `guest_movie_status`).
    pub fn tick_guest_code(&mut self, now_ms: i64) -> i32 {
        let status = self.tick(now_ms);
        guest_movie_status(status.name())
    }

    /// `pause(paused)` in `media/playback.ts` over the stored
    /// position (wall-free form used by callers without a clock).
    pub fn pause(&mut self, paused: bool) {
        self.pause_with(self.start_ms + self.position_ms + self.paused_duration_ms, paused);
    }

    /// Clock-aware pause (`PlaybackClock.pause` in `media/playback.ts`):
    /// freezing the clock accumulates `paused_duration` on resume
    /// so elapsed does not jump across the pause.
    pub fn pause_with(&mut self, now_ms: i64, paused: bool) {
        let wall = now_ms.max(0);
        if paused && self.paused_at_ms.is_none() && self.status == PlaybackStatus::Playing {
            self.paused_at_ms = Some(wall);
            self.status = PlaybackStatus::Paused;
        } else if !paused && self.paused_at_ms.is_some() && self.status == PlaybackStatus::Paused {
            let paused_at = self.paused_at_ms.take().unwrap();
            self.paused_duration_ms += (wall - paused_at).max(0);
            self.status = PlaybackStatus::Playing;
        }
    }

    /// `skip` in `media/playback.ts` (`finish("skipped")`).
    pub fn skip(&mut self) {
        if self.completed {
            return;
        }
        self.status = PlaybackStatus::Ended;
        self.decoder_status = PlaybackStatus::Ended;
        self.completed = true;
        self.paused_at_ms = Some(self.start_ms + self.position_ms + self.paused_duration_ms);
    }

    /// `stop` in `media/playback.ts` (`finish("stopped")`).
    pub fn stop(&mut self) {
        if self.completed {
            return;
        }
        self.status = PlaybackStatus::Stopped;
        self.decoder_status = PlaybackStatus::Stopped;
        self.completed = true;
        self.closed = true;
        self.paused_at_ms = Some(self.start_ms + self.position_ms + self.paused_duration_ms);
    }
}

/// One movie checkpoint entry (`captureCheckpoint` movie leg in
/// `cinematics.ts` over `CinematicPlayback.captureCheckpoint`
/// plus the mixer PCM lane).
#[derive(Clone, Debug, PartialEq)]
pub struct CheckpointMovie {
    pub index: usize,
    pub asset: String,
    pub mode: CinematicMode,
    pub playback: PlaybackState,
    pub mixer_gain: f64,
    pub mixer_samples: u64,
}

/// Whole-owner checkpoint (`captureCheckpoint` in
/// `cinematics.ts`): versioned, idle-checked.
#[derive(Clone, Debug, PartialEq)]
pub struct CinematicCheckpoint {
    pub version: i64,
    pub sources: Vec<String>,
    pub movies: Vec<CheckpointMovie>,
}

/// Live cinematic owner (`ApplicationQ3Cinematics` in
/// `cinematics.ts`): slot occupancy plus per-slot playback and
/// mixer state, decoder facts, pending-load accounting and
/// checkpoint capture/restore over the `scores` record layouts.
#[derive(Clone, Debug, Default)]
pub struct CinematicOwner {
    slots: CinematicSlots,
    playbacks: HashMap<usize, PlaybackState>,
    mixer: HashMap<usize, MixerLane>,
    decoders: HashMap<usize, DecoderState>,
    closed: bool,
    restoring: bool,
    pending_loads: usize,
}

impl CinematicOwner {
    /// Empty owner.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the owner is closed.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Pending loads (`pendingLoads` in `cinematics.ts`); the
    /// checkpoint requires an idle live owner.
    pub fn pending_loads(&self) -> usize {
        self.pending_loads
    }

    /// `playMode` in `cinematics.ts`: prepares the decoder,
    /// allocates the first free slot, creates playback + mixer
    /// state, and returns the handle index.
    pub fn play(&mut self, path: &str, mode: &CinematicMode, duration_ms: i64) -> Result<usize, String> {
        if self.restoring {
            return Err("Cinematic restore has not completed".to_string());
        }
        if self.closed {
            return Err("UI cinematics are closed".to_string());
        }
        // `playGuest` dedup: an existing movie path reuses its handle.
        if let Some(index) = self.slots.handle_for_path(path) {
            return Ok(index);
        }
        let index = self.slots.allocate().ok_or_else(|| "CIN_HandleForVideo: none free".to_string())?;
        let decoder = DecoderState::prepare(path)?;
        self.pending_loads += 1;
        // The headless decode is synchronous (no bytes I/O).
        self.pending_loads = self.pending_loads.saturating_sub(1);
        self.decoders.insert(index, decoder);
        self.slots.insert_movie(index, path)?;
        self.playbacks.insert(index, PlaybackState::new(mode, duration_ms));
        self.mixer.insert(index, MixerLane::new(mode));
        Ok(index)
    }

    /// `playGuest` in `cinematics.ts`: the system bit (1) routes
    /// to the system-cinematic host (headless: slot occupancy via
    /// `CinematicSlots::insert_system`); otherwise the movie leg
    /// maps the guest bits to a mode, prepares, dedups by source
    /// path and plays; returns `-1` for a missing/unsupported
    /// decoder (`MissingCinematicError` leg in TS), otherwise the
    /// handle.
    pub fn play_guest(&mut self, path: &str, bits: i32, duration_ms: i64) -> Result<i32, String> {
        if (bits & GUEST_SYSTEM) != 0 {
            if self.restoring {
                return Err("Cinematic restore has not completed".to_string());
            }
            if self.closed {
                return Err("UI cinematics are closed".to_string());
            }
            // System leg: first free slot across movies and systems.
            let index = self.slots.allocate().ok_or_else(|| "CIN_HandleForVideo: none free".to_string())?;
            self.slots.insert_system(index, path)?;
            return Ok(index as i32);
        }
        let mode = CinematicMode::from_guest_bits(bits);
        match self.play(path, &mode, duration_ms) {
            Ok(index) => Ok(index as i32),
            Err(error) if error.contains("Unsupported") || error.contains("Missing") => Ok(-1),
            Err(error) => Err(error),
        }
    }

    /// `runGuest` in `cinematics.ts`: system handles tick via
    /// `guest_system_status`; movie handles tick the playback and
    /// map via `guest_movie_status`; ends/stops the slot on
    /// `stopped`.
    pub fn run_guest(&mut self, handle: usize, now_ms: i64) -> i32 {
        if self.slots.is_system(handle) {
            // Headless system cinematic: no driver, reports playing
            // (the host would supply the live `status`).
            return guest_system_status("playing");
        }
        let Some(state) = self.playbacks.get_mut(&handle) else {
            return guest_status::STOPPED;
        };
        let code = state.tick_guest_code(now_ms);
        // Accumulate PCM samples while playing and audible.
        let silent = state.silent;
        let playing = state.status == PlaybackStatus::Playing;
        if let Some(lane) = self.mixer.get_mut(&handle) {
            if playing && !silent {
                lane.samples += 480;
            }
        }
        let stopped = code == guest_status::STOPPED;
        if stopped {
            self.stop(handle);
        }
        code
    }

    /// `run` in `cinematics.ts` (non-guest tick): advances the
    /// movie playback clock one step without guest status mapping.
    pub fn run(&mut self, handle: usize, now_ms: i64) -> PlaybackStatus {
        let Some(state) = self.playbacks.get_mut(&handle) else {
            return PlaybackStatus::Stopped;
        };
        state.tick(now_ms)
    }

    /// `stopGuest` in `cinematics.ts`: clears the slot and
    /// playback, always reports `stopped`.
    pub fn stop_guest(&mut self, handle: usize) -> i32 {
        self.stop(handle);
        guest_status::STOPPED
    }

    /// `stop` in `cinematics.ts`.
    pub fn stop(&mut self, handle: usize) -> bool {
        self.pending_loads = self.pending_loads.saturating_sub(0);
        let mut stopped = false;
        if let Some(state) = self.playbacks.get_mut(&handle) {
            state.stop();
            stopped = true;
        }
        self.playbacks.remove(&handle);
        self.mixer.remove(&handle);
        self.decoders.remove(&handle);
        stopped |= self.slots.stop(handle);
        stopped
    }

    /// Checkpoint sources (`sources` in `captureCheckpoint`).
    pub fn checkpoint_sources(&self) -> Vec<String> {
        self.decoders
            .values()
            .map(|decoder| decoder.path.clone())
            .collect()
    }

    /// `captureCheckpoint` in `cinematics.ts`: requires an idle
    /// live owner; builds the versioned checkpoint with slot
    /// validation over [`CinematicSlots::validate_checkpoint`].
    pub fn capture_checkpoint(&self) -> Result<CinematicCheckpoint, String> {
        if self.closed || self.restoring || self.pending_loads != 0 {
            return Err("Cinematic checkpoint requires an idle live owner".to_string());
        }
        let sources = self.checkpoint_sources();
        let source_set: HashSet<String> = sources.iter().cloned().collect();
        let movies: Vec<CheckpointMovie> = {
            let mut owned = Vec::new();
            let mut slots: Vec<(usize, String)> = self
                .playbacks
                .iter()
                .map(|(index, state)| {
                    let path = self.decoders.get(index).map(|d| d.path.clone()).unwrap_or_default();
                    (*index, path)
                })
                .collect();
            slots.sort_by_key(|(index, _)| *index);
            let refs: Vec<(usize, &str)> = slots.iter().map(|(index, path)| (*index, path.as_str())).collect();
            CinematicSlots::validate_checkpoint(&refs, &source_set)?;
            for (index, _) in slots {
                let Some(state) = self.playbacks.get(&index) else {
                    continue;
                };
                let decoder = self.decoders.get(&index);
                let asset = decoder.map(|d| d.path.clone()).unwrap_or_default();
                let lane = self.mixer.get(&index);
                owned.push(CheckpointMovie {
                    index,
                    asset,
                    mode: CinematicMode {
                        loop_flag: state.loop_flag,
                        hold: state.hold,
                        silent: state.silent,
                        shader: state.shader,
                    },
                    playback: state.clone(),
                    mixer_gain: lane.map(|lane| lane.gain).unwrap_or(0.0),
                    mixer_samples: lane.map(|lane| lane.samples).unwrap_or(0),
                });
            }
            owned
        };
        Ok(CinematicCheckpoint {
            version: CHECKPOINT_VERSION,
            sources,
            movies,
        })
    }

    /// `restoreCheckpoint` in `cinematics.ts`: requires an
    /// unpublished empty owner; validates version, unique slots
    /// under 16 and present sources, then recreates playback,
    /// decoder and mixer state.
    pub fn restore_checkpoint(&mut self, checkpoint: &CinematicCheckpoint) -> Result<(), String> {
        if self.closed
            || self.restoring
            || self.playbacks.len() != 0
            || self.decoders.len() != 0
            || self.pending_loads != 0
        {
            return Err("Cinematic restore requires an unpublished empty owner".to_string());
        }
        if checkpoint.version != CHECKPOINT_VERSION {
            return Err("invalid cinematic checkpoint version".to_string());
        }
        let sources: HashSet<String> = checkpoint.sources.iter().cloned().collect();
        let refs: Vec<(usize, &str)> = checkpoint
            .movies
            .iter()
            .map(|movie| (movie.index, movie.asset.as_str()))
            .collect();
        CinematicSlots::validate_checkpoint(&refs, &sources)?;
        self.restoring = true;
        let result = (|| -> Result<(), String> {
            for movie in &checkpoint.movies {
                let decoder = DecoderState::prepare(&movie.asset)?;
                self.decoders.insert(movie.index, decoder);
                self.slots.insert_movie(movie.index, &movie.asset)?;
                self.playbacks.insert(movie.index, movie.playback.clone());
                self.mixer.insert(
                    movie.index,
                    MixerLane {
                        gain: movie.mixer_gain,
                        audience: "seat".to_string(),
                        samples: movie.mixer_samples,
                    },
                );
            }
            Ok(())
        })();
        self.restoring = false;
        if result.is_err() {
            for index in checkpoint.movies.iter().map(|movie| movie.index).collect::<Vec<_>>() {
                self.stop(index);
            }
            self.decoders.clear();
        }
        result
    }

    /// `close` in `cinematics.ts`.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        for index in self.playbacks.keys().cloned().collect::<Vec<_>>() {
            self.stop(index);
        }
        self.decoders.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_resolution_and_gating() {
        assert_eq!(resolve_cinematic_name("intro"), "video/intro.roq");
        assert_eq!(resolve_cinematic_name("video/intro"), "video/intro.roq");
        assert_eq!(resolve_cinematic_name("video/intro.roq"), "video/intro.roq");
        assert!(cinematic_prepare_error("video/a.roq", true, 10).is_none());
        assert_eq!(
            cinematic_prepare_error("video/a.roq", false, 0).unwrap(),
            "Missing cinematic video/a.roq"
        );
        assert!(cinematic_prepare_error("video/a.mkv", true, 10)
            .unwrap()
            .contains("Unsupported"));
    }

    #[test]
    fn mode_bits() {
        let mode = CinematicMode::from_guest_bits(2 | 4 | 8 | 16);
        assert!(mode.loop_flag);
        assert!(mode.hold);
        assert!(mode.silent);
        assert!(mode.shader);
        let default = CinematicMode::play_default();
        assert!(default.loop_flag && default.silent && !default.hold && !default.shader);
    }

    #[test]
    fn slot_allocation() {
        let mut slots = CinematicSlots::new();
        assert_eq!(slots.allocate(), Some(0));
        slots.insert_movie(0, "video/a.roq").unwrap();
        assert_eq!(slots.allocate(), Some(1));
        assert_eq!(slots.handle_for_path("video/a.roq"), Some(0));
        assert!(slots.insert_movie(0, "video/b.roq").is_err());
        assert!(slots.stop(0));
        assert!(!slots.stop(0));
        assert_eq!(slots.allocate(), Some(0));
    }

    #[test]
    fn guest_status_mapping() {
        assert_eq!(guest_system_status("held"), 0);
        assert_eq!(guest_system_status("playing"), 1);
        assert_eq!(guest_system_status("ended"), 2);
        assert_eq!(guest_movie_status("looped"), 5);
        assert_eq!(guest_movie_status("held"), 0);
    }

    #[test]
    fn checkpoint_validation() {
        let sources: HashSet<String> = ["video/a.roq".to_string()].into_iter().collect();
        assert!(CinematicSlots::validate_checkpoint(&[(0, "video/a.roq")], &sources).is_ok());
        assert!(CinematicSlots::validate_checkpoint(&[(16, "video/a.roq")], &sources).is_err());
        assert!(
            CinematicSlots::validate_checkpoint(&[(0, "video/missing.roq")], &sources).is_err()
        );
        let (dir, _name, _format) = cinematic_record("video/intro.roq");
        // TS campaign-cinematic: path kept if already prefixed with video/
        assert_eq!(dir, "video/intro.roq");
        assert!(cinematic_record_valid("video/intro.roq"));
    }
}
