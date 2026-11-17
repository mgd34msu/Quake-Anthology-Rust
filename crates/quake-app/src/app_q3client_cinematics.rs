// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client cinematics live layer.
//! Port of `src/app/bootstrap/q3-client/cinematics.ts`
//! (`ApplicationQ3Cinematics`) over `media/playback.ts`
//! (`CinematicPlayback`), `media/audio.ts` (`CinematicMixer` /
//! `cinematicAudio`), `media/types.ts`, `media/still.ts`
//! (`cinematicPcx` -> `image` format) and the `CinematicImage`
//! usage in `media/presentation.ts`: 16-slot allocation over
//! movies + system cinematics + pending systems, the prepared
//! `sources` cache (asset path -> resolved source name, format
//! and resource id), the `q3-cinematic:<n>` consumer namespace
//! and seat/material targets, `prepare` / `play` / `playMode` /
//! `createMovie` / `playGuest` bit mapping and dedup,
//! `runGuest`/`stopGuest` status codes over `sourceStatus`,
//! per-movie live `rect` (`setExtents`, `drawGuest`, `draw`
//! current-frame gating), system-cinematic `createSystem`
//! current-token and `publishRestored` legs, decoder/mixer
//! playback state (tick changed/dirty, pause/skip/stop/close,
//! finish reasons, loop/hold/ended, still-image held state,
//! clock offset checkpoint, PCM lane gain/pause/stop/sample
//! checkpoints), and checkpoint capture/restore (version,
//! sources + resource ids, rect finiteness, movie/system slot
//! validation, mixer/system capability gates). Actual mount
//! I/O, frame decoding (`cinematicBytes`/`cinematicPcx`),
//! dimensions probing, image allocation/commit/release and
//! material compilation stay host-bound; this module owns
//! playback state, slot occupancy, path/extension gating,
//! decoder facts, mixer lanes, and checkpoint facts over the
//! existing `scores` cinematic record layouts.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Consumer counter (`nextConsumer` in `cinematics.ts`).
static NEXT_CONSUMER: AtomicUsize = AtomicUsize::new(0);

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

/// Draw rectangle (`Rect` in the TS contracts; checkpoint
/// restore requires every component finite).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CinematicRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl CinematicRect {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self { x, y, width, height }
    }

    /// `rect.field(..).finite()` checks in `restoreCheckpoint`.
    pub fn is_finite(&self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.width.is_finite() && self.height.is_finite()
    }
}

/// Playback target (`CinematicTarget` in `media/types.ts`):
/// a seat, or a material when the mode is a shader cinematic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CinematicTarget {
    Seat(String),
    Material(String),
}

/// End reason (`CinematicEndReason` in `media/types.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CinematicEndReason {
    Finished,
    Skipped,
    Stopped,
}

impl CinematicEndReason {
    pub fn name(self) -> &'static str {
        match self {
            CinematicEndReason::Finished => "finished",
            CinematicEndReason::Skipped => "skipped",
            CinematicEndReason::Stopped => "stopped",
        }
    }
}

/// `Media clock must be finite and nonnegative`
/// (`PlaybackClock.readWall`); wall samples are integral here.
pub fn validate_media_clock(now_ms: i64) -> Result<i64, String> {
    if now_ms < 0 {
        return Err("Media clock must be finite and nonnegative".to_string());
    }
    Ok(now_ms)
}

/// Whether an error is a `MissingCinematicError` (absent,
/// unsupported, or undecodable) as distinguished by
/// `instanceof` in `playGuest`.
pub fn is_missing_cinematic_error(error: &str) -> bool {
    error.starts_with("Missing cinematic ")
        || error.starts_with("Unsupported cinematic format: ")
        || error.starts_with("Undecodable cinematic ")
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

/// Missing-cinematic gate including the decode leg:
/// absent/unsupported/undecodable (`cinematicBytes` /
/// `cinematicPcx` throwing in `prepare`).
pub fn cinematic_prepare_error_decodable(
    name: &str,
    present: bool,
    bytes_len: usize,
    decodable: bool,
) -> Option<String> {
    if let Some(error) = cinematic_prepare_error(name, present, bytes_len) {
        return Some(error);
    }
    if !decodable {
        return Some(format!("Undecodable cinematic {name}"));
    }
    None
}

/// Playback format for a resolved extension (`pcx` decodes to
/// a still `image` source via `cinematicPcx`).
pub fn cinematic_source_format(extension: &str) -> String {
    if extension.eq_ignore_ascii_case("pcx") {
        "image".to_string()
    } else {
        extension.to_ascii_lowercase()
    }
}

/// Cinematic mode (`Q3CinematicMode`, including its `rect`).
#[derive(Clone, Debug, PartialEq)]
pub struct CinematicMode {
    pub loop_flag: bool,
    pub hold: bool,
    pub silent: bool,
    pub shader: bool,
    pub rect: CinematicRect,
}

impl CinematicMode {
    /// `play` defaults: loop, silent.
    pub fn play_default() -> Self {
        Self::play_default_rect(CinematicRect::default())
    }

    /// `play(asset, rect)` defaults with an explicit rect.
    pub fn play_default_rect(rect: CinematicRect) -> Self {
        Self {
            loop_flag: true,
            hold: false,
            silent: true,
            shader: false,
            rect,
        }
    }

    /// `playGuest` bit mapping.
    pub fn from_guest_bits(bits: i32) -> Self {
        Self::from_guest_bits_rect(bits, CinematicRect::default())
    }

    /// `playGuest(path, rect, bits)` bit mapping with rect.
    pub fn from_guest_bits_rect(bits: i32, rect: CinematicRect) -> Self {
        Self {
            loop_flag: (bits & GUEST_LOOP) != 0,
            hold: (bits & GUEST_HOLD) != 0,
            silent: (bits & GUEST_SILENT) != 0,
            shader: (bits & GUEST_SHADER) != 0,
            rect,
        }
    }

    pub fn with_rect(mut self, rect: CinematicRect) -> Self {
        self.rect = rect;
        self
    }
}

/// Slot occupancy for movies plus system cinematics and
/// pending (in-flight) system cinematics (`movies` /
/// `systems` / `pendingSystems` share the 16-slot scan).
#[derive(Clone, Debug, Default)]
pub struct CinematicSlots {
    movies: HashMap<usize, String>,
    systems: HashMap<usize, String>,
    pending_systems: HashSet<usize>,
}

impl CinematicSlots {
    pub fn new() -> Self {
        Self::default()
    }

    /// `playMode` scan: first slot free of movies, systems
    /// and pending systems, None when full (`index >= 16`).
    pub fn allocate(&self) -> Option<usize> {
        (0..MAX_CINEMATIC_SLOTS).find(|index| {
            !self.movies.contains_key(index)
                && !self.systems.contains_key(index)
                && !self.pending_systems.contains(index)
        })
    }

    /// Reserve a pending system slot (`createSystem` token).
    pub fn reserve_pending_system(&mut self, index: usize) -> Result<(), String> {
        if index >= MAX_CINEMATIC_SLOTS {
            return Err("CIN_HandleForVideo: none free".to_string());
        }
        if self.movies.contains_key(&index)
            || self.systems.contains_key(&index)
            || self.pending_systems.contains(&index)
        {
            return Err(format!("cinematic slot {index} occupied"));
        }
        self.pending_systems.insert(index);
        Ok(())
    }

    /// `pendingSystems.delete(handle)`.
    pub fn clear_pending(&mut self, index: usize) -> bool {
        self.pending_systems.remove(&index)
    }

    /// `pendingSystems.clear()` (`close`).
    pub fn clear_all_pending(&mut self) {
        self.pending_systems.clear();
    }

    pub fn is_pending(&self, index: usize) -> bool {
        self.pending_systems.contains(&index)
    }

    pub fn pending_len(&self) -> usize {
        self.pending_systems.len()
    }

    /// Sorted movie slot indices (`[...movies]` order is
    /// insertion order in TS; sorted for determinism here).
    pub fn movie_indices(&self) -> Vec<usize> {
        let mut indices: Vec<usize> = self.movies.keys().cloned().collect();
        indices.sort_unstable();
        indices
    }

    /// Sorted system slot indices.
    pub fn system_indices(&self) -> Vec<usize> {
        let mut indices: Vec<usize> = self.systems.keys().cloned().collect();
        indices.sort_unstable();
        indices
    }

    pub fn insert_movie(&mut self, index: usize, path: &str) -> Result<(), String> {
        if index >= MAX_CINEMATIC_SLOTS {
            return Err("CIN_HandleForVideo: none free".to_string());
        }
        if self.movies.contains_key(&index)
            || self.systems.contains_key(&index)
            || self.pending_systems.contains(&index)
        {
            return Err(format!("cinematic slot {index} occupied"));
        }
        self.movies.insert(index, path.to_string());
        Ok(())
    }

    pub fn insert_system(&mut self, index: usize, path: &str) -> Result<(), String> {
        if index >= MAX_CINEMATIC_SLOTS {
            return Err("CIN_HandleForVideo: none free".to_string());
        }
        self.pending_systems.remove(&index);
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
        self.pending_systems.remove(&index);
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

/// One prepared entry in the `sources` cache (`prepare`
/// in `cinematics.ts`): keyed by the original asset path,
/// holding the resolved source name (`source.source`), the
/// playback format (`roq`/`cin`/`ogv`, or `image` for PCX
/// stills) and the resolved resource id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedSource {
    pub asset_path: String,
    pub name: String,
    pub format: String,
    pub resource_id: String,
}

/// Decoder facts for one movie (`CinematicSource` + playback
/// decoder checkpoint in `media/playback.ts`): resolved path,
/// extension, playback format, asset path, resource id,
/// prepared flag and decoded-frame count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecoderState {
    pub path: String,
    pub extension: String,
    pub format: String,
    pub asset_path: String,
    pub resource_id: String,
    pub prepared: bool,
    pub decoded_frames: u64,
}

impl DecoderState {
    /// Prepare a decoder (`prepare` leg): resolves the name,
    /// gates on the supported extension (`roq`/`cin`/`ogv`/`pcx`).
    pub fn prepare(path: &str) -> Result<Self, String> {
        let resolved = resolve_cinematic_name(path);
        Self::prepare_with(path, true, 1, true, &resolved)
    }

    /// Prepare with host load facts (mounted bytes present,
    /// length, decodable, resource id): missing, unsupported
    /// and undecodable are `MissingCinematicError` legs.
    pub fn prepare_with(
        path: &str,
        present: bool,
        bytes_len: usize,
        decodable: bool,
        resource_id: &str,
    ) -> Result<Self, String> {
        let resolved = resolve_cinematic_name(path);
        if let Some(error) =
            cinematic_prepare_error_decodable(&resolved, present, bytes_len, decodable)
        {
            return Err(error);
        }
        let extension = cinematic_extension_of(&resolved)
            .ok_or_else(|| format!("Unsupported cinematic format: {}", cinematic_extension(&resolved).to_ascii_lowercase()))?;
        let format = cinematic_source_format(&extension);
        Ok(Self {
            path: resolved,
            extension,
            format,
            asset_path: path.to_string(),
            resource_id: resource_id.to_string(),
            prepared: true,
            decoded_frames: 0,
        })
    }

    /// The `sources`-cache entry for this decoder.
    pub fn prepared_source(&self) -> PreparedSource {
        PreparedSource {
            asset_path: self.asset_path.clone(),
            name: self.path.clone(),
            format: self.format.clone(),
            resource_id: self.resource_id.clone(),
        }
    }
}

/// One PCM mixer lane (`cinematicAudio` in `media/audio.ts`
/// over `CinematicMixer.queueStream`/`stopStream`/`pauseStream`,
/// plus `captureStreamCheckpoint`/`restoreStreamCheckpoint`):
/// gain, audience seat, pause/stop flags and accumulated
/// sample count for one movie slot. A movie has one lane
/// regardless of renderer or video format; `cinematicAudio`
/// defaults its gain to 1 (`silent` suppresses decoded audio
/// blocks at the decoder, not the lane gain).
#[derive(Clone, Debug, PartialEq)]
pub struct MixerLane {
    pub gain: f64,
    pub audience: String,
    pub samples: u64,
    pub paused: bool,
    pub stopped: bool,
}

impl MixerLane {
    /// New lane (`cinematicAudio(mixer, id)` gain default 1,
    /// audience is the owning seat as re-targeted in
    /// `createMovie`'s `onAudio`).
    pub fn new(_mode: &CinematicMode) -> Self {
        Self {
            gain: 1.0,
            audience: "seat".to_string(),
            samples: 0,
            paused: false,
            stopped: false,
        }
    }

    /// `queueStream` leg: accumulate queued PCM samples.
    pub fn queue(&mut self, samples: u64) {
        if !self.stopped && !self.paused {
            self.samples += samples;
        }
    }

    /// `pauseStream` leg (`onAudioPause`).
    pub fn pause(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// `stopStream` leg (`onAudioReset`).
    pub fn stop_stream(&mut self) {
        self.stopped = true;
    }
}

/// One tick result (`CinematicTick` in `media/types.ts`):
/// playback status, retained frame index (headless stand-in
/// for the copied `CinematicFrame`) and the changed flag
/// (initial dirty picture or a newly decoded frame).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaybackTick {
    pub status: PlaybackStatus,
    pub frame_index: Option<u64>,
    pub changed: bool,
}

/// Timeline record (`CinematicTimeline` in `media/types.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct CinematicTimeline {
    pub source: String,
    pub elapsed_ms: i64,
    pub status: PlaybackStatus,
    pub loop_count: u64,
    pub source_time_ms: i64,
}

/// Playback state machine (`CinematicPlayback` in
/// `media/playback.ts`): status (`playing`/`paused`/`held`/
/// `ended`/`stopped` plus the `looped` decoder status), frame
/// revision, position and loop/hold behaviour over the existing
/// `CinematicMode` bit mapping. `tick` advances the clock,
/// loops or holds at the duration boundary, and ends otherwise.
/// The inner clock mirrors `PlaybackClock` in `media/playback.ts`:
/// `elapsed = max(0, offset + (paused_at ?? wall) - start - paused_duration)`.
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
    /// Restored clock offset (`PlaybackClock.offset`).
    pub offset_ms: i64,
    /// Whether a picture has been decoded (`picture !== null`,
    /// the `currentFrame` / draw gate).
    pub has_frame: bool,
    /// Initial-picture dirty flag consumed by the next tick.
    pub dirty: bool,
    /// Finish reason once completed (`finish(reason)`).
    pub end_reason: Option<CinematicEndReason>,
    /// Playback format (`roq`/`cin`/`ogv`/`image`); still
    /// images never advance in `tick`.
    pub source_format: String,
}

impl PlaybackState {
    /// New playing state for a mode and duration.
    pub fn new(mode: &CinematicMode, duration_ms: i64) -> Self {
        Self::new_for_format(mode, duration_ms, "roq")
    }

    /// New state for a source format (constructor legs in
    /// `CinematicPlayback`): `cin`/`ogv` start with a dirty
    /// initial picture, a still `image` starts held with its
    /// picture and a paused clock, `roq` has no picture until
    /// the first decoded frame.
    pub fn new_for_format(mode: &CinematicMode, duration_ms: i64, format: &str) -> Self {
        let mut state = Self {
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
            offset_ms: 0,
            has_frame: false,
            dirty: false,
            end_reason: None,
            source_format: format.to_string(),
        };
        match format {
            "cin" | "ogv" => {
                state.has_frame = true;
                state.dirty = true;
            }
            "image" => {
                state.has_frame = true;
                state.dirty = true;
                state.status = PlaybackStatus::Held;
                state.paused_at_ms = Some(0);
            }
            _ => {}
        }
        state
    }

    /// Clock elapsed at wall `now_ms` (`PlaybackClock.sample`):
    /// `max(0, offset + (paused_at ?? now) - start - paused_duration)`.
    /// Initializes `start_ms` on the first non-negative wall
    /// sample so a zero start never inverts the subtraction.
    pub fn elapsed_ms(&mut self, now_ms: i64) -> i64 {
        if self.start_ms == 0 && self.position_ms == 0 && self.frame_index == 0 && self.offset_ms == 0 {
            // First sample arms the start; a genuine wall 0 keeps start 0.
            if now_ms > 0 {
                self.start_ms = now_ms;
            }
        }
        let sampled = self.paused_at_ms.unwrap_or(now_ms);
        (self.offset_ms + sampled - self.start_ms - self.paused_duration_ms).max(0)
    }

    /// Wall time corresponding to the stored position
    /// (inverse of the clock sample, for wall-free callers).
    fn wall_for_position(&self) -> i64 {
        self.start_ms + (self.position_ms - self.offset_ms) + self.paused_duration_ms
    }

    /// Clock checkpoint (`PlaybackClock.captureCheckpoint`):
    /// elapsed at `now_ms` and whether the clock is paused.
    pub fn capture_clock(&mut self, now_ms: i64) -> (i64, bool) {
        (self.elapsed_ms(now_ms), self.paused_at_ms.is_some())
    }

    /// Restore a clock checkpoint (`PlaybackClock` over a
    /// saved checkpoint): offset is the saved elapsed, and a
    /// paused clock restarts paused at the new start.
    pub fn restore_clock(&mut self, elapsed_ms: i64, paused: bool, now_ms: i64) -> Result<(), String> {
        if elapsed_ms < 0 {
            return Err("negative elapsed time".to_string());
        }
        let start = validate_media_clock(now_ms)?;
        self.offset_ms = elapsed_ms;
        self.start_ms = start;
        self.paused_duration_ms = 0;
        self.paused_at_ms = if paused { Some(start) } else { None };
        self.position_ms = elapsed_ms;
        Ok(())
    }

    /// Literal checkpoint validation against the source it
    /// was captured for (`format`/`loop`/`hold`/`silent`/
    /// `shader` literals in the `CinematicPlayback`
    /// constructor over a saved checkpoint).
    pub fn validate_against(&self, format: &str, mode: &CinematicMode) -> Result<(), String> {
        if !format.is_empty() && self.source_format != format {
            return Err("cinematic checkpoint format mismatch".to_string());
        }
        if self.loop_flag != mode.loop_flag
            || self.hold != mode.hold
            || self.silent != mode.silent
            || self.shader != mode.shader
        {
            return Err("cinematic checkpoint mode mismatch".to_string());
        }
        Ok(())
    }

    /// Retained frame index (`currentFrame`): `None` before
    /// the first decoded picture.
    pub fn current_frame_index(&self) -> Option<u64> {
        if self.has_frame {
            Some(self.frame_index)
        } else {
            None
        }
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

    /// `timeline` as a named record over a source name.
    pub fn timeline_record(&self, source: &str) -> CinematicTimeline {
        CinematicTimeline {
            source: source.to_string(),
            elapsed_ms: self.position_ms,
            status: self.status,
            loop_count: self.loop_count,
            source_time_ms: self.position_ms,
        }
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

    /// `finish(reason)` in `media/playback.ts`: completes,
    /// pauses the clock and releases the input (`closed`);
    /// the owner mirrors the `onAudioReset`/`onComplete` legs.
    fn finish(&mut self, reason: CinematicEndReason, wall_ms: i64) {
        if self.completed {
            return;
        }
        self.completed = true;
        self.closed = true;
        self.end_reason = Some(reason);
        if self.paused_at_ms.is_none() {
            self.paused_at_ms = Some(wall_ms.max(0));
        }
    }

    /// One tick at clock `now_ms` (`tick()` in
    /// `media/playback.ts`): the changed flag starts from the
    /// dirty initial picture, a playing non-still movie
    /// advances the clock position and frame revision, and
    /// either loops (`looped` decoder status), holds (`held`,
    /// clock paused) or ends (`ended`, `finish("finished")`)
    /// at the duration boundary. Paused/held/ended/stopped
    /// and still-image states are stable (no advance).
    /// Position is the `PlaybackClock` elapsed (wall minus
    /// pauses), not the raw wall value.
    pub fn tick_detail(&mut self, now_ms: i64) -> PlaybackTick {
        let mut changed = self.dirty;
        self.dirty = false;
        if !self.completed
            && self.status == PlaybackStatus::Playing
            && self.source_format != "image"
        {
            // Arm the clock start on the first tick so elapsed
            // is relative rather than absolute wall time.
            if self.frame_index == 0 && self.start_ms == 0 && self.position_ms == 0 && self.offset_ms == 0 {
                if now_ms > 0 {
                    self.start_ms = now_ms;
                }
            }
            let elapsed = self.elapsed_ms(now_ms);
            self.position_ms = elapsed;
            self.frame_index += 1;
            self.revision += 1;
            self.has_frame = true;
            changed = true;
            if self.duration_ms <= 0 {
                self.status = PlaybackStatus::Ended;
                self.decoder_status = PlaybackStatus::Ended;
                self.finish(CinematicEndReason::Finished, now_ms);
            } else if elapsed >= self.duration_ms {
                if self.loop_flag {
                    let wraps = (elapsed / self.duration_ms.max(1)) as u64;
                    self.loop_count += wraps;
                    self.position_ms = elapsed % self.duration_ms;
                    self.decoder_status = PlaybackStatus::Looped;
                    // The next tick reports `playing` again until
                    // the next wrap (TS `decoderStatus` stays
                    // `looped` until the next decoder tick).
                } else if self.hold {
                    self.status = PlaybackStatus::Held;
                    self.decoder_status = PlaybackStatus::Held;
                    self.position_ms = self.duration_ms;
                    self.paused_at_ms = Some(now_ms.max(0));
                } else {
                    self.status = PlaybackStatus::Ended;
                    self.decoder_status = PlaybackStatus::Ended;
                    self.position_ms = self.duration_ms;
                    self.finish(CinematicEndReason::Finished, now_ms);
                }
            } else {
                self.decoder_status = PlaybackStatus::Playing;
            }
        }
        PlaybackTick {
            status: self.status,
            frame_index: self.current_frame_index(),
            changed,
        }
    }

    /// Status-only tick (retained form of [`Self::tick_detail`]).
    pub fn tick(&mut self, now_ms: i64) -> PlaybackStatus {
        self.tick_detail(now_ms).status
    }

    /// `runGuest` code for this playback at `now_ms`: the
    /// movie leg switches on `sourceStatus` (so a loop wrap
    /// reports `5`), not on the plain playback status.
    pub fn tick_guest_code(&mut self, now_ms: i64) -> i32 {
        self.tick(now_ms);
        guest_movie_status(self.source_status().name())
    }

    /// `pause(paused)` in `media/playback.ts` over the stored
    /// position (wall-free form used by callers without a clock).
    pub fn pause(&mut self, paused: bool) {
        self.pause_with(self.wall_for_position(), paused);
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
        let wall = self.wall_for_position();
        self.finish(CinematicEndReason::Skipped, wall);
    }

    /// `stop` in `media/playback.ts` (`finish("stopped")`).
    pub fn stop(&mut self) {
        if self.completed {
            return;
        }
        self.status = PlaybackStatus::Stopped;
        self.decoder_status = PlaybackStatus::Stopped;
        let wall = self.wall_for_position();
        self.finish(CinematicEndReason::Stopped, wall);
    }

    /// `close` in `media/playback.ts`: `stop()` plus input
    /// release (already released when a finish completed it).
    pub fn close_playback(&mut self) {
        self.stop();
        self.closed = true;
    }
}

/// One movie checkpoint entry (`captureCheckpoint` movie leg in
/// `cinematics.ts` over `CinematicPlayback.captureCheckpoint`
/// plus the mixer PCM lane). `asset` is the original asset
/// path (`movie.asset.path`); `mode.rect` is the live rect.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckpointMovie {
    pub index: usize,
    pub asset: String,
    pub mode: CinematicMode,
    pub playback: PlaybackState,
    pub mixer_gain: f64,
    pub mixer_samples: u64,
}

/// One checkpoint source (`{path, resource}` in
/// `captureCheckpoint`): prepared asset path + resource id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckpointSource {
    pub path: String,
    pub resource_id: String,
}

/// One system checkpoint entry (`{index, checkpoint}` in
/// `captureCheckpoint`); the opaque TS checkpoint value is
/// carried as a tag plus the host status/publication facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckpointSystem {
    pub index: usize,
    pub status: PlaybackStatus,
    pub checkpoint_tag: String,
    pub can_publish: bool,
}

/// Whole-owner checkpoint (`captureCheckpoint` in
/// `cinematics.ts`): versioned, idle-checked.
#[derive(Clone, Debug, PartialEq)]
pub struct CinematicCheckpoint {
    pub version: i64,
    pub systems: Vec<CheckpointSystem>,
    pub sources: Vec<CheckpointSource>,
    pub movies: Vec<CheckpointMovie>,
}

/// System cinematic handle facts (`SystemCinematicHandle`:
/// live `status`, plus whether the optional
/// `captureCheckpoint`/`publishRestored` legs exist and the
/// effects of `skip()`/`stop()`/`publishRestored()`), over
/// the `host.open` request (`{name, loop, hold, silent}`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemCinematicState {
    pub name: String,
    pub loop_flag: bool,
    pub hold: bool,
    pub silent: bool,
    pub status: PlaybackStatus,
    pub can_checkpoint: bool,
    pub checkpoint_tag: String,
    pub can_publish: bool,
    pub published: bool,
    pub skipped: bool,
    pub stopped: bool,
}

impl SystemCinematicState {
    /// Handle from a `playGuest` system request.
    pub fn new(name: &str, bits: i32, status: PlaybackStatus) -> Self {
        Self {
            name: name.to_string(),
            loop_flag: (bits & GUEST_LOOP) != 0,
            hold: (bits & GUEST_HOLD) != 0,
            silent: (bits & GUEST_SILENT) != 0,
            status,
            can_checkpoint: true,
            checkpoint_tag: String::new(),
            can_publish: true,
            published: false,
            skipped: false,
            stopped: false,
        }
    }
}

/// One draw fact (`draw` -> `drawPic(rect, picture)`): the
/// rect used, the material picture name
/// (`<namespace>:<index>`), and the frame drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct CinematicDraw {
    pub handle: usize,
    pub rect: CinematicRect,
    pub picture_name: String,
    pub revision: u64,
    pub frame_index: u64,
}

/// Live cinematic owner (`ApplicationQ3Cinematics` in
/// `cinematics.ts`): slot occupancy plus per-slot playback and
/// mixer state, decoder facts, pending-load accounting and
/// checkpoint capture/restore over the `scores` record layouts.
#[derive(Clone, Debug)]
pub struct CinematicOwner {
    slots: CinematicSlots,
    playbacks: HashMap<usize, PlaybackState>,
    mixer: HashMap<usize, MixerLane>,
    decoders: HashMap<usize, DecoderState>,
    sources: HashMap<String, PreparedSource>,
    source_order: Vec<String>,
    systems_state: HashMap<usize, SystemCinematicState>,
    movie_assets: HashMap<usize, String>,
    movie_modes: HashMap<usize, CinematicMode>,
    rects: HashMap<usize, CinematicRect>,
    namespace: String,
    seat: String,
    system_host_attached: bool,
    system_host_can_restore: bool,
    mixer_can_checkpoint: bool,
    mixer_can_restore: bool,
    closed: bool,
    restoring: bool,
    pending_loads: usize,
}

impl Default for CinematicOwner {
    fn default() -> Self {
        Self::new()
    }
}

impl CinematicOwner {
    /// Empty owner; claims the next `q3-cinematic:<n>`
    /// namespace (`++nextConsumer` in the TS constructor).
    pub fn new() -> Self {
        Self {
            slots: CinematicSlots::new(),
            playbacks: HashMap::new(),
            mixer: HashMap::new(),
            decoders: HashMap::new(),
            sources: HashMap::new(),
            source_order: Vec::new(),
            systems_state: HashMap::new(),
            movie_assets: HashMap::new(),
            movie_modes: HashMap::new(),
            rects: HashMap::new(),
            namespace: format!("q3-cinematic:{}", NEXT_CONSUMER.fetch_add(1, Ordering::Relaxed) + 1),
            seat: "seat".to_string(),
            system_host_attached: false,
            system_host_can_restore: false,
            mixer_can_checkpoint: true,
            mixer_can_restore: true,
            closed: false,
            restoring: false,
            pending_loads: 0,
        }
    }

    /// Owner for a seat (constructor `seat` argument).
    pub fn with_seat(seat: &str) -> Self {
        let mut owner = Self::new();
        owner.seat = seat.to_string();
        owner
    }

    /// Attach the system-cinematic host (`system?` argument;
    /// `can_restore` mirrors `system.restore !== undefined`).
    pub fn set_system_host(&mut self, attached: bool, can_restore: bool) {
        self.system_host_attached = attached;
        self.system_host_can_restore = attached && can_restore;
    }

    /// Mixer stream-checkpoint capabilities
    /// (`captureStreamCheckpoint`/`restoreStreamCheckpoint`
    /// presence on the `CinematicMixer`).
    pub fn set_mixer_checkpointable(&mut self, can_capture: bool, can_restore: bool) {
        self.mixer_can_checkpoint = can_capture;
        self.mixer_can_restore = can_restore;
    }

    pub fn namespace(&self) -> &str {
        &self.namespace
    }

    pub fn seat(&self) -> &str {
        &self.seat
    }

    /// PCM lane / material picture id (`<namespace>:<index>`).
    pub fn lane_id(&self, index: usize) -> String {
        format!("{}:{}", self.namespace, index)
    }

    /// Playback target for a movie slot (`shader` selects the
    /// material target, otherwise the seat target).
    pub fn target_of(&self, index: usize) -> Option<CinematicTarget> {
        self.movie_modes.get(&index).map(|mode| {
            if mode.shader {
                CinematicTarget::Material(self.lane_id(index))
            } else {
                CinematicTarget::Seat(self.seat.clone())
            }
        })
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

    /// Pending system opens (`pendingSystems.size`).
    pub fn pending_systems(&self) -> usize {
        self.slots.pending_len()
    }

    /// A prepared source by asset path (`sources.get(path)`).
    pub fn prepared_source(&self, path: &str) -> Option<&PreparedSource> {
        self.sources.get(path)
    }

    /// Live system-cinematic facts for a handle.
    pub fn system_state(&self, handle: usize) -> Option<&SystemCinematicState> {
        self.systems_state.get(&handle)
    }

    /// Host-driven system status update (`handle.status`).
    pub fn set_system_status(&mut self, handle: usize, status: PlaybackStatus) {
        self.set_system_status_name(handle, status);
    }

    fn set_system_status_name(&mut self, handle: usize, status: PlaybackStatus) {
        if let Some(system) = self.systems_state.get_mut(&handle) {
            system.status = status;
        }
    }

    /// Live draw rect for a movie (`movie.rect`).
    pub fn rect_of(&self, handle: usize) -> Option<CinematicRect> {
        self.rects.get(&handle).copied()
    }

    /// Original asset path for a movie (`movie.asset.path`).
    pub fn movie_asset_of(&self, handle: usize) -> Option<&str> {
        self.movie_assets.get(&handle).map(String::as_str)
    }

    /// `prepare(path)` in `cinematics.ts` (also the `owner.prepare`
    /// facade): loads into the `sources` cache on first use and
    /// returns the asset path. Host load facts stand in for the
    /// mounted bytes: absent/empty, unsupported extension and
    /// undecodable bytes are `MissingCinematicError` legs.
    pub fn prepare(
        &mut self,
        path: &str,
        present: bool,
        bytes_len: usize,
        decodable: bool,
        resource_id: &str,
    ) -> Result<String, String> {
        self.prepare_inner(path, present, bytes_len, decodable, resource_id, false)
    }

    fn prepare_inner(
        &mut self,
        path: &str,
        present: bool,
        bytes_len: usize,
        decodable: bool,
        resource_id: &str,
        restoring: bool,
    ) -> Result<String, String> {
        if self.restoring && !restoring {
            return Err("Cinematic restore has not completed".to_string());
        }
        if self.closed {
            return Err("UI cinematics are closed".to_string());
        }
        if !self.sources.contains_key(path) {
            self.pending_loads += 1;
            let decoder = DecoderState::prepare_with(path, present, bytes_len, decodable, resource_id);
            self.pending_loads = self.pending_loads.saturating_sub(1);
            let decoder = decoder?;
            if self.closed {
                return Err("UI cinematic loaded after close".to_string());
            }
            self.sources.insert(path.to_string(), decoder.prepared_source());
            self.source_order.push(path.to_string());
        }
        Ok(path.to_string())
    }

    /// `createMovie` in `cinematics.ts`: builds playback, PCM
    /// lane and picture facts at an exact slot from a prepared
    /// source; a checkpoint playback replaces the fresh state
    /// (restore leg). Dimension probing, image allocation and
    /// material compilation stay host-bound.
    fn create_movie(
        &mut self,
        index: usize,
        asset_path: &str,
        mode: &CinematicMode,
        duration_ms: i64,
        checkpoint: Option<PlaybackState>,
    ) -> Result<usize, String> {
        let prepared = self
            .sources
            .get(asset_path)
            .cloned()
            .ok_or_else(|| format!("Unprepared cinematic {asset_path}"))?;
        let playback = checkpoint
            .unwrap_or_else(|| PlaybackState::new_for_format(mode, duration_ms, &prepared.format));
        let decoder = DecoderState {
            path: prepared.name.clone(),
            extension: cinematic_extension(&prepared.name).to_ascii_lowercase(),
            format: prepared.format.clone(),
            asset_path: asset_path.to_string(),
            resource_id: prepared.resource_id.clone(),
            prepared: true,
            decoded_frames: 0,
        };
        // Movie slots key on the resolved source name
        // (`movie.path = prepared.source.source`).
        self.slots.insert_movie(index, &prepared.name)?;
        self.decoders.insert(index, decoder);
        self.playbacks.insert(index, playback);
        self.mixer.insert(index, MixerLane::new(mode));
        self.movie_assets.insert(index, asset_path.to_string());
        self.movie_modes.insert(index, mode.clone());
        self.rects.insert(index, mode.rect);
        Ok(index)
    }

    /// `playMode` in `cinematics.ts`: requires a prepared
    /// source, allocates the first free slot, and returns
    /// `None` when full (TS `undefined`).
    pub fn try_play_mode(
        &mut self,
        path: &str,
        mode: &CinematicMode,
        duration_ms: i64,
    ) -> Result<Option<usize>, String> {
        if self.restoring {
            return Err("Cinematic restore has not completed".to_string());
        }
        if self.closed {
            return Err("UI cinematics are closed".to_string());
        }
        if !self.sources.contains_key(path) {
            return Err(format!("Unprepared cinematic {path}"));
        }
        let Some(index) = self.slots.allocate() else {
            return Ok(None);
        };
        self.create_movie(index, path, mode, duration_ms, None).map(Some)
    }

    /// Prepared-source play; a full slot table is an error.
    pub fn play_prepared(
        &mut self,
        path: &str,
        mode: &CinematicMode,
        duration_ms: i64,
    ) -> Result<usize, String> {
        self.try_play_mode(path, mode, duration_ms)?
            .ok_or_else(|| "CIN_HandleForVideo: none free".to_string())
    }

    /// `play(asset, rect)` in `cinematics.ts`: the loop+silent
    /// defaults over a prepared source.
    pub fn play_asset(
        &mut self,
        path: &str,
        rect: CinematicRect,
        duration_ms: i64,
    ) -> Result<Option<usize>, String> {
        self.try_play_mode(path, &CinematicMode::play_default_rect(rect), duration_ms)
    }

    /// Convenience retained from the earlier port: prepare on
    /// first use (host facts default to present/decodable,
    /// resource id is the resolved name), then `playMode`.
    pub fn play(&mut self, path: &str, mode: &CinematicMode, duration_ms: i64) -> Result<usize, String> {
        if !self.sources.contains_key(path) {
            let resolved = resolve_cinematic_name(path);
            self.prepare(path, true, 1, true, &resolved)?;
        }
        self.play_prepared(path, mode, duration_ms)
    }

    /// `createSystem` token leg: reserves the pending slot,
    /// and an open that completes after close (or after its
    /// reservation was dropped) stops the handle and errors
    /// with `System cinematic loaded after close`.
    fn create_system(
        &mut self,
        index: usize,
        state: SystemCinematicState,
        still_current: bool,
    ) -> Result<(), String> {
        self.slots.reserve_pending_system(index)?;
        if self.closed || !still_current {
            self.slots.clear_pending(index);
            return Err("System cinematic loaded after close".to_string());
        }
        let name = state.name.clone();
        self.systems_state.insert(index, state);
        self.slots.insert_system(index, &name)?;
        self.slots.clear_pending(index);
        Ok(())
    }

    /// `publishRestored` in `cinematics.ts`.
    pub fn publish_restored(&mut self) -> Result<(), String> {
        if self.closed || self.restoring {
            return Err("Cinematic owner cannot publish before restore completes".to_string());
        }
        for system in self.systems_state.values_mut() {
            if system.can_publish {
                system.published = true;
            }
        }
        Ok(())
    }

    /// `playGuest(path, rect, bits)` in `cinematics.ts` with
    /// host load facts for the movie leg: the system bit (1)
    /// routes to the attached system host with a
    /// `{name, loop, hold, silent}` request; otherwise the
    /// movie leg prepares (missing -> `-1`), dedups by
    /// resolved source name and plays.
    #[allow(clippy::too_many_arguments)]
    pub fn play_guest_with_load(
        &mut self,
        path: &str,
        rect: CinematicRect,
        bits: i32,
        duration_ms: i64,
        present: bool,
        bytes_len: usize,
        decodable: bool,
        resource_id: &str,
    ) -> Result<i32, String> {
        if self.restoring {
            return Err("Cinematic restore has not completed".to_string());
        }
        if (bits & GUEST_SYSTEM) != 0 {
            if self.closed {
                return Err("UI cinematics are closed".to_string());
            }
            if !self.system_host_attached {
                return Err("System cinematic requires an attached client transition owner".to_string());
            }
            let index = self
                .slots
                .allocate()
                .ok_or_else(|| "CIN_HandleForVideo: none free".to_string())?;
            let state = SystemCinematicState::new(path, bits, PlaybackStatus::Playing);
            self.create_system(index, state, true)?;
            return Ok(index as i32);
        }
        match self.prepare(path, present, bytes_len, decodable, resource_id) {
            Ok(_) => {}
            Err(error) if is_missing_cinematic_error(&error) => return Ok(-1),
            Err(error) => return Err(error),
        }
        if self.closed {
            return Err("UI cinematic loaded after close".to_string());
        }
        let prepared_name = self.sources.get(path).map(|prepared| prepared.name.clone());
        if let Some(name) = prepared_name {
            if let Some(index) = self.slots.handle_for_path(&name) {
                return Ok(index as i32);
            }
        }
        let mode = CinematicMode::from_guest_bits_rect(bits, rect);
        let played = self.try_play_mode(path, &mode, duration_ms)?;
        let index = played.ok_or_else(|| "CIN_HandleForVideo: none free".to_string())?;
        Ok(index as i32)
    }

    /// `playGuest` retained form (zero rect, present/decodable
    /// host facts): extension gating still yields `-1`.
    pub fn play_guest(&mut self, path: &str, bits: i32, duration_ms: i64) -> Result<i32, String> {
        let resolved = resolve_cinematic_name(path);
        self.play_guest_with_load(
            path,
            CinematicRect::default(),
            bits,
            duration_ms,
            true,
            1,
            true,
            &resolved,
        )
    }

    /// `runGuest` in `cinematics.ts`: a system handle maps its
    /// live status (`held` 0, `playing`/`paused` 1, otherwise
    /// stop + 2); a movie handle ticks and switches on
    /// `sourceStatus` (`looped` 5), stopping on ended/stopped.
    pub fn run_guest(&mut self, handle: usize, now_ms: i64) -> i32 {
        if let Some(system) = self.systems_state.get(&handle) {
            let code = guest_system_status(system.status.name());
            if code == guest_status::STOPPED {
                self.stop(handle);
            }
            return code;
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
                lane.queue(480);
            }
        }
        if code == guest_status::STOPPED {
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

    /// Movie pause with its mixer leg (`pause` ->
    /// `onAudioPause` -> `pauseStream`, only on a transition).
    pub fn pause(&mut self, handle: usize, now_ms: i64, paused: bool) {
        let Some(state) = self.playbacks.get_mut(&handle) else {
            return;
        };
        let before = state.status;
        state.pause_with(now_ms, paused);
        if state.status != before {
            if let Some(lane) = self.mixer.get_mut(&handle) {
                lane.pause(paused);
            }
        }
    }

    /// `stopGuest` in `cinematics.ts`: drops any pending
    /// system, skips a system handle (not `stop`), otherwise
    /// stops the movie; always reports `stopped` (2).
    pub fn stop_guest(&mut self, handle: usize) -> i32 {
        self.slots.clear_pending(handle);
        if let Some(mut system) = self.systems_state.remove(&handle) {
            system.skipped = true;
            self.slots.stop(handle);
        } else {
            self.stop(handle);
        }
        guest_status::STOPPED
    }

    /// `drawGuest` in `cinematics.ts`: draw at the movie's
    /// live rect.
    pub fn draw_guest(&self, handle: usize) -> Option<CinematicDraw> {
        let rect = self.rects.get(&handle).copied()?;
        self.draw(handle, rect)
    }

    /// `setExtents` in `cinematics.ts`.
    pub fn set_extents(&mut self, handle: usize, rect: CinematicRect) {
        if self.playbacks.contains_key(&handle) {
            self.rects.insert(handle, rect);
        }
    }

    /// `draw` in `cinematics.ts`: no movie or no decoded
    /// frame draws nothing; otherwise a `drawPic` of the
    /// material picture at the given rect (not `movie.rect`).
    pub fn draw(&self, handle: usize, rect: CinematicRect) -> Option<CinematicDraw> {
        let state = self.playbacks.get(&handle)?;
        let frame_index = state.current_frame_index()?;
        Some(CinematicDraw {
            handle,
            rect,
            picture_name: self.lane_id(handle),
            revision: state.revision,
            frame_index,
        })
    }

    /// `stop` in `cinematics.ts` (also the `owner.stopSlot`
    /// facade): drops any pending system, stops a system
    /// handle, otherwise closes the movie playback, stops
    /// its PCM lane and frees the slot. Prepared sources
    /// are retained.
    pub fn stop(&mut self, handle: usize) -> bool {
        self.slots.clear_pending(handle);
        if let Some(mut system) = self.systems_state.remove(&handle) {
            system.stopped = true;
            self.slots.stop(handle);
            return true;
        }
        let mut stopped = false;
        if let Some(state) = self.playbacks.get_mut(&handle) {
            state.close_playback();
            stopped = true;
        }
        if let Some(lane) = self.mixer.get_mut(&handle) {
            lane.stop_stream();
        }
        self.playbacks.remove(&handle);
        self.mixer.remove(&handle);
        self.decoders.remove(&handle);
        self.movie_assets.remove(&handle);
        self.movie_modes.remove(&handle);
        self.rects.remove(&handle);
        stopped |= self.slots.stop(handle);
        stopped
    }

    /// `owner.stopSlot` facade in `cinematics.ts`.
    pub fn stop_slot(&mut self, index: usize) -> bool {
        self.stop(index)
    }

    /// Checkpoint source paths (`sources` keys in
    /// `captureCheckpoint`, insertion order).
    pub fn checkpoint_sources(&self) -> Vec<String> {
        self.source_order.clone()
    }

    /// `captureCheckpoint` in `cinematics.ts`: requires an idle
    /// live owner (no pending loads or systems), a
    /// checkpoint-capable mixer when movies exist, and
    /// checkpoint-capable system handles; each movie mode
    /// carries the live rect (`{...mode, rect: {...movie.rect}}`).
    pub fn capture_checkpoint(&self) -> Result<CinematicCheckpoint, String> {
        if self.closed || self.restoring || self.pending_loads != 0 || self.slots.pending_len() != 0 {
            return Err("Cinematic checkpoint requires an idle live owner".to_string());
        }
        if !self.mixer_can_checkpoint && !self.playbacks.is_empty() {
            return Err("Cinematic mixer cannot checkpoint its owned PCM lanes".to_string());
        }
        let mut systems = Vec::new();
        for index in self.slots.system_indices() {
            let Some(system) = self.systems_state.get(&index) else {
                continue;
            };
            if !system.can_checkpoint {
                return Err(
                    "System cinematic checkpoint requires its attached client transition checkpoint"
                        .to_string(),
                );
            }
            systems.push(CheckpointSystem {
                index,
                status: system.status,
                checkpoint_tag: system.checkpoint_tag.clone(),
                can_publish: system.can_publish,
            });
        }
        let sources: Vec<CheckpointSource> = self
            .source_order
            .iter()
            .filter_map(|path| self.sources.get(path))
            .map(|source| CheckpointSource {
                path: source.asset_path.clone(),
                resource_id: source.resource_id.clone(),
            })
            .collect();
        let source_set: HashSet<String> = sources.iter().map(|source| source.path.clone()).collect();
        let indices = self.slots.movie_indices();
        let refs: Vec<(usize, &str)> = indices
            .iter()
            .map(|index| {
                (
                    *index,
                    self.movie_assets.get(index).map(String::as_str).unwrap_or_default(),
                )
            })
            .collect();
        CinematicSlots::validate_checkpoint(&refs, &source_set)?;
        let mut movies = Vec::new();
        for index in indices {
            let Some(state) = self.playbacks.get(&index) else {
                continue;
            };
            if !self.mixer_can_checkpoint {
                return Err("Cinematic mixer cannot checkpoint its owned PCM lanes".to_string());
            }
            let mut mode = self.movie_modes.get(&index).cloned().unwrap_or_else(|| CinematicMode {
                loop_flag: state.loop_flag,
                hold: state.hold,
                silent: state.silent,
                shader: state.shader,
                rect: CinematicRect::default(),
            });
            mode.rect = self.rects.get(&index).copied().unwrap_or(mode.rect);
            let lane = self.mixer.get(&index);
            movies.push(CheckpointMovie {
                index,
                asset: self.movie_assets.get(&index).cloned().unwrap_or_default(),
                mode,
                playback: state.clone(),
                mixer_gain: lane.map(|lane| lane.gain).unwrap_or(0.0),
                mixer_samples: lane.map(|lane| lane.samples).unwrap_or(0),
            });
        }
        Ok(CinematicCheckpoint {
            version: CHECKPOINT_VERSION,
            systems,
            sources,
            movies,
        })
    }

    /// `restoreCheckpoint` in `cinematics.ts` (resource ids
    /// taken from the checkpoint; see
    /// [`Self::restore_checkpoint_with_resources`] for the
    /// current-mount comparison).
    pub fn restore_checkpoint(&mut self, checkpoint: &CinematicCheckpoint) -> Result<(), String> {
        self.restore_checkpoint_with_resources(checkpoint, &HashMap::new())
    }

    /// Full `restoreCheckpoint`: requires an unpublished empty
    /// owner; validates version, duplicate sources, finite
    /// rects, disjoint movie/system slots under 16 and present
    /// sources, mixer/system restore capability, then prepares
    /// every source (failing on a changed resource id from
    /// `current_resources`), recreates systems (each must have
    /// a publication owner) and movies with their PCM lanes.
    /// Any failure stops everything created and clears sources.
    pub fn restore_checkpoint_with_resources(
        &mut self,
        checkpoint: &CinematicCheckpoint,
        current_resources: &HashMap<String, String>,
    ) -> Result<(), String> {
        if self.closed
            || self.restoring
            || !self.playbacks.is_empty()
            || !self.sources.is_empty()
            || !self.systems_state.is_empty()
            || self.slots.pending_len() != 0
            || self.pending_loads != 0
        {
            return Err("Cinematic restore requires an unpublished empty owner".to_string());
        }
        if checkpoint.version != CHECKPOINT_VERSION {
            return Err("invalid cinematic checkpoint version".to_string());
        }
        let mut source_set: HashSet<String> = HashSet::new();
        for source in &checkpoint.sources {
            if !source_set.insert(source.path.clone()) {
                return Err("duplicate cinematic source".to_string());
            }
        }
        for movie in &checkpoint.movies {
            if !movie.mode.rect.is_finite() {
                return Err("invalid cinematic rect".to_string());
            }
        }
        let movie_refs: Vec<(usize, &str)> = checkpoint
            .movies
            .iter()
            .map(|movie| (movie.index, movie.asset.as_str()))
            .collect();
        let system_refs: Vec<(usize, &str)> = checkpoint
            .systems
            .iter()
            .map(|system| (system.index, system.checkpoint_tag.as_str()))
            .collect();
        CinematicSlots::validate_owner_checkpoint(&movie_refs, &system_refs, &source_set)?;
        if !checkpoint.systems.is_empty() && !self.system_host_can_restore {
            return Err(
                "System cinematic restore requires its attached client transition checkpoint"
                    .to_string(),
            );
        }
        if !self.mixer_can_restore && !checkpoint.movies.is_empty() {
            return Err("Cinematic mixer cannot restore its owned PCM lanes".to_string());
        }
        self.restoring = true;
        let result = (|| -> Result<(), String> {
            for source in &checkpoint.sources {
                let current_id = current_resources
                    .get(&source.path)
                    .cloned()
                    .unwrap_or_else(|| source.resource_id.clone());
                self.prepare_inner(&source.path, true, 1, true, &current_id, true)?;
                let prepared_id = self
                    .sources
                    .get(&source.path)
                    .map(|prepared| prepared.resource_id.clone())
                    .unwrap_or_default();
                if prepared_id != source.resource_id {
                    return Err(format!("cinematic resource changed: {}", source.path));
                }
            }
            if self.closed {
                return Err("Cinematic restore completed after close".to_string());
            }
            for system in &checkpoint.systems {
                if !self.system_host_can_restore {
                    return Err(
                        "System cinematic restore requires its attached client transition checkpoint"
                            .to_string(),
                    );
                }
                let mut state = SystemCinematicState::new("", 0, system.status);
                state.checkpoint_tag = system.checkpoint_tag.clone();
                state.can_publish = system.can_publish;
                self.create_system(system.index, state, true)?;
                let publishable = self
                    .systems_state
                    .get(&system.index)
                    .map(|restored| restored.can_publish)
                    .unwrap_or(false);
                if !publishable {
                    return Err("Restored system cinematic has no publication owner".to_string());
                }
            }
            for movie in &checkpoint.movies {
                let format = self
                    .sources
                    .get(&movie.asset)
                    .map(|prepared| prepared.format.clone())
                    .unwrap_or_default();
                movie.playback.validate_against(&format, &movie.mode)?;
                self.create_movie(
                    movie.index,
                    &movie.asset,
                    &movie.mode,
                    movie.playback.duration_ms,
                    Some(movie.playback.clone()),
                )?;
                if !self.mixer_can_restore {
                    return Err("Cinematic mixer cannot restore its owned PCM lanes".to_string());
                }
                // `restoreStreamCheckpoint({id, gain: 1,
                // audience: seat}, pcm)`: the saved lane gain
                // and samples ride the PCM checkpoint here.
                self.mixer.insert(
                    movie.index,
                    MixerLane {
                        gain: movie.mixer_gain,
                        audience: "seat".to_string(),
                        samples: movie.mixer_samples,
                        paused: false,
                        stopped: false,
                    },
                );
            }
            Ok(())
        })();
        self.restoring = false;
        if result.is_err() {
            let indices: Vec<usize> = self
                .slots
                .movie_indices()
                .into_iter()
                .chain(self.slots.system_indices())
                .collect();
            for index in indices {
                self.stop(index);
            }
            self.sources.clear();
            self.source_order.clear();
            self.decoders.clear();
        }
        result
    }

    /// `close` in `cinematics.ts`: stops every movie and
    /// system, drops pending systems and clears sources.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.slots.clear_all_pending();
        for index in self.slots.movie_indices() {
            self.stop(index);
        }
        for index in self.slots.system_indices() {
            self.stop(index);
        }
        self.sources.clear();
        self.source_order.clear();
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
