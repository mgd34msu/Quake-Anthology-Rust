// SPDX-License-Identifier: GPL-2.0-or-later
//! Application music host (live class) and Q2 event-sound host tables.
//!
//! Port of `src/app/bootstrap/audio/music.ts` (`ApplicationMusic`,
//! `MusicSource`) joined with `src/app/bootstrap/audio/q2-events.ts`
//! (`Q2EventSound`, `q2EntitySound`, `q2MuzzleSounds`,
//! `q2MonsterMuzzleSounds`). Pure kernels already ported in
//! `scores.rs` (`world_music_track`, `q1_music_fallback_alternate`,
//! `music_file_cue`, `shuffled_tracks`, the Q2 muzzle/entity tables)
//! are reused, not re-declared. The `UnifiedAudio` engine, sound
//! banks, and PCM streaming stay behind the [`MusicPlaybackHost`]
//! seam; selection state, volume validation, shuffle bags, and the
//! `music`/`cd` command parsers are real. The numbered-track path
//! carries the `CdMusic` semantics of `src/audio/music.ts` (CD
//! remap, zero-padded candidate names, pause/resume, playing
//! track) against that seam, and the catalog soundtrack fallbacks
//! (`q1MusicFallback`, `musicFallback`) read the sync installed
//! catalog.

use quake_content::catalog_index::{SyncAvailability, SyncInstalledCatalog};

use crate::scores::{music_file_cue, shuffled_tracks, world_music_track, MuzzleFlashSound};

/// Music gain default (`private gain = 0.25` in TS).
pub const DEFAULT_MUSIC_GAIN: f64 = 0.25;
/// CD remap capacity (`Array.from({ length: 100 })` in TS).
pub const CD_REMAP_LEN: usize = 100;
/// Xatrix remastered soundtrack table (`audio/music.ts`).
pub const XATRIX_TRACKS: [i64; 10] = [9, 13, 14, 7, 16, 2, 15, 3, 4, 18];

/// Q2 event sound (`Q2EventSound` in `audio/q2-events.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2EventSound {
    pub path: String,
    pub channel: i64,
    pub attenuation: i64,
    pub volume: f64,
    pub delay_seconds: f64,
}

/// `q2EntitySound` host form (events 1-6, `None` otherwise).
/// `step_rand` feeds the `player/stepN` pick: the TS random's low
/// two bits (`(random() & 3) + 1`).
pub fn q2_entity_sound_host(event: i64, step_rand: i64) -> Option<Q2EventSound> {
    let step_index = (step_rand & 3) + 1;
    let (path, channel, attenuation) = crate::scores::q2_entity_sound(event, Some(step_index - 1))?;
    Some(Q2EventSound {
        path,
        channel,
        attenuation,
        volume: 1.0,
        delay_seconds: 0.0,
    })
}

/// `q2MuzzleSounds` host form (flash with the fired bit cleared).
pub fn q2_muzzle_sounds_host(
    flash: i64,
    silenced: bool,
    machine_rand: i64,
    rerelease: bool,
) -> Vec<Q2EventSound> {
    crate::scores::q2_muzzle_sounds(flash, silenced, machine_rand, rerelease)
        .into_iter()
        .map(|(path, channel, volume, delay_seconds)| Q2EventSound {
            path,
            channel,
            attenuation: 1,
            volume,
            delay_seconds,
        })
        .collect()
}

/// `q2MonsterMuzzleSounds` host form: `None` is an uncovered
/// flash, `Some(vec)` a covered table (empty when silent). The
/// scores kernel returns paths only, so the TS table's
/// attenuation-0 rows (flashes 73..=77, 138, 152, and the
/// rerelease 134) are restored here.
pub fn q2_monster_muzzle_sounds_host(
    flash: i64,
    rand: i64,
    rerelease: bool,
) -> Option<Vec<Q2EventSound>> {
    match crate::scores::q2_monster_muzzle_sound(flash, rerelease, rand) {
        MuzzleFlashSound::Uncovered => None,
        MuzzleFlashSound::Silent => Some(Vec::new()),
        MuzzleFlashSound::Sound(path) => Some(vec![Q2EventSound {
            path: path.to_string(),
            channel: 1,
            attenuation: match flash {
                73..=77 | 138 | 152 => 0,
                134 if rerelease => 0,
                _ => 1,
            },
            volume: 1.0,
            delay_seconds: 0.0,
        }]),
    }
}

/// CD track controls (`MusicControls` in `audio/music.ts`): the
/// enabled flag plus the 1..=99 remap (index 0 identity).
#[derive(Clone, Debug)]
pub struct MusicControls {
    pub enabled: bool,
    remap: [i64; CD_REMAP_LEN],
}

impl MusicControls {
    /// Identity remap (0..=99), enabled.
    pub fn new() -> Self {
        let mut remap = [0i64; CD_REMAP_LEN];
        for (index, slot) in remap.iter_mut().enumerate() {
            *slot = index as i64;
        }
        Self {
            enabled: true,
            remap,
        }
    }

    /// `mappedTrack`: table lookup with identity fallback.
    pub fn mapped_track(&self, track: i64) -> i64 {
        if track >= 0 && (track as usize) < CD_REMAP_LEN {
            self.remap[track as usize]
        } else {
            track
        }
    }

    /// `remappedTracks` (indices 1..=99).
    pub fn remapped_tracks(&self) -> Vec<i64> {
        self.remap[1..].to_vec()
    }

    /// `setRemap`: at most 99 tracks in 0..=255.
    pub fn set_remap(&mut self, tracks: &[i64]) -> Result<(), String> {
        if tracks.len() >= CD_REMAP_LEN {
            return Err("CD remap exceeds 99 tracks".to_string());
        }
        for track in tracks {
            if !(0..=255).contains(track) {
                return Err("Invalid CD track".to_string());
            }
        }
        for (index, track) in tracks.iter().enumerate() {
            self.remap[index + 1] = *track;
        }
        Ok(())
    }

    /// `reset`: enabled with identity remap.
    pub fn reset(&mut self) {
        self.enabled = true;
        for (index, slot) in self.remap.iter_mut().enumerate() {
            *slot = index as i64;
        }
    }
}

impl Default for MusicControls {
    fn default() -> Self {
        Self::new()
    }
}

/// Q2 soundtrack remap (`remapQ2MusicTrack` in `audio/music.ts`):
/// disc profiles and out-of-range tracks pass through; remastered
/// rogue gains +10; xatrix reads the table.
pub fn remap_q2_music_track(track: i64, remastered: bool, campaign: &str) -> i64 {
    if !remastered || !(2..=11).contains(&track) {
        return track;
    }
    let game = campaign.to_ascii_lowercase();
    if game == "rogue" {
        return track + 10;
    }
    if game == "xatrix" {
        if let Some(mapped) = XATRIX_TRACKS.get((track - 2) as usize) {
            return *mapped;
        }
    }
    track
}

/// `ownTreeInstalled` in `audio/music.ts`: a fallback borrows the
/// alternate edition's own soundtrack; a product installed only
/// through a sibling-tree or Steam add-on copy of the selected
/// edition's files has no soundtrack of its own to lend. The sync
/// catalog splits the TS `userContent` record into `user_root`
/// plus user archives, so `user_root` presence is the TS
/// `userContent !== null` test.
fn own_tree_installed(
    catalog: &SyncInstalledCatalog,
    expectation_id: Option<&str>,
) -> Option<String> {
    let expectation_id = expectation_id?;
    catalog
        .products
        .iter()
        .find(|candidate| {
            candidate.expectation_id == expectation_id
                && candidate.availability == SyncAvailability::Installed
                && (candidate.loose_root.is_some() || candidate.user_root.is_some())
        })
        .map(|product| product.id.clone())
}

/// `q1MusicFallback` in `audio/music.ts`: only the official
/// original campaigns share numbered soundtracks across Q1
/// editions. `Err` mirrors the TS `catalog.product` throw on an
/// unknown content id.
pub fn q1_music_fallback(
    content: &str,
    catalog: &SyncInstalledCatalog,
) -> Result<Option<String>, String> {
    let selected = catalog.product(content)?;
    let alternate = crate::scores::q1_music_fallback_alternate(&selected.expectation_id);
    Ok(own_tree_installed(catalog, alternate))
}

/// `musicFallback` in `audio/music.ts`: supplement a classic Q2
/// install only when its own music files do not satisfy a cue.
pub fn music_fallback(
    content: &str,
    catalog: &SyncInstalledCatalog,
) -> Result<Option<String>, String> {
    if let Some(paired) = q1_music_fallback(content, catalog)? {
        return Ok(Some(paired));
    }
    let selected = catalog.product(content)?;
    if selected.family != "q2" || selected.edition != "classic" {
        return Ok(None);
    }
    Ok(own_tree_installed(catalog, Some("q2-rerelease-baseq2")))
}

/// Music source (`MusicSource` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MusicSource {
    pub content: String,
    pub family: String,
    pub edition: String,
    pub campaign: String,
}

/// Which open tier answers a track (primary bank vs fallback).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MusicTier {
    Primary,
    Fallback,
}

/// Host seam for the `UnifiedAudio` engine and sound banks.
pub trait MusicPlaybackHost {
    /// Open a music path; `true` when a stream is reachable.
    fn open_music(&mut self, tier: MusicTier, path: &str) -> bool;
    /// Attach the world player (music engine join).
    fn attach_world_player(&mut self);
    /// Stop world music (`stopMusic("world")` in TS).
    fn stop_world_music(&mut self);
    /// Set player volume.
    fn set_player_volume(&mut self, volume: f64);
    /// Print a line (`this.print` in TS).
    fn print(&mut self, text: &str);
    /// Pause the world player (`CdMusic.pause` in TS).
    fn pause_player(&mut self) {}
    /// Resume the world player (`CdMusic.resume` in TS).
    fn resume_player(&mut self) {}
}

/// Outcome of a `play`/`start_track` request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayOutcome {
    Started,
    SkippedSameCue,
    SkippedEmpty,
    Unavailable,
    NoSource,
    Noop,
}

/// Outcome of an automatic-shuffle step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutomaticOutcome {
    Started,
    Noop,
}

/// Playback reason (TS `stopPlayback` reasons).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackReason {
    Manual,
    Source,
}

struct CurrentMusic {
    source: MusicSource,
    has_fallback: bool,
    track: String,
    looping: bool,
    authored_cue: String,
}

struct AutomaticMusic {
    cue: String,
    tracks: Vec<String>,
    bag: Vec<String>,
    shuffle: bool,
    completed: u64,
}

/// `ApplicationMusic` live host (`audio/music.ts`): one world
/// soundtrack owns the shared engine's intro/loop stream.
pub struct ApplicationMusicHost<H: MusicPlaybackHost> {
    host: H,
    current: Option<CurrentMusic>,
    automatic: Option<AutomaticMusic>,
    request: u64,
    gain: f64,
    controls: MusicControls,
    playing: bool,
    paused: bool,
    playing_track: Option<i64>,
    completed: u64,
    random_seed: u32,
}

impl<H: MusicPlaybackHost> ApplicationMusicHost<H> {
    /// New host with the default 0.25 gain.
    pub fn new(host: H) -> Self {
        Self::with_controls(host, MusicControls::new())
    }

    /// New host with an injected [`MusicControls`] (the TS
    /// constructor's `controls` argument): the enabled/remap state
    /// already lives with the caller and is shared with the host,
    /// like the `readonly controls` field in TS.
    pub fn with_controls(host: H, controls: MusicControls) -> Self {
        Self {
            host,
            current: None,
            automatic: None,
            request: 0,
            gain: DEFAULT_MUSIC_GAIN,
            controls,
            playing: false,
            paused: false,
            playing_track: None,
            completed: 0,
            random_seed: 1,
        }
    }

    /// Seed the shuffle stream (the injected `random` in the TS
    /// constructor, in deterministic sync form).
    pub fn set_random_seed(&mut self, seed: u32) {
        self.random_seed = seed;
    }

    /// Whether a stream is started (`player.playing` in TS).
    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// Whether the player is paused (`player.paused` in TS).
    pub fn paused(&self) -> bool {
        self.paused
    }

    /// CD-remapped track now playing (`cd.playingTrack` in TS).
    pub fn playing_track(&self) -> Option<i64> {
        self.playing_track
    }

    /// Completed plays seam counter (`player.completedPlays`).
    pub fn completed_plays(&self) -> u64 {
        self.completed
    }

    /// Decoder fault report (`player.onFault` in TS `select`):
    /// the player has already stopped itself, so only the
    /// warning reaches the console.
    pub fn on_fault(&mut self, message: &str) {
        self.playing = false;
        let text = format!("WARNING: music playback stopped: {message}\n");
        self.host.print(&text);
    }

    /// `CdMusic.pause` in TS: unconditional.
    pub fn pause(&mut self) {
        self.paused = true;
        self.host.pause_player();
    }

    /// `CdMusic.resume` in TS: only while CD music is enabled.
    pub fn resume(&mut self) {
        if self.controls.enabled {
            self.paused = false;
            self.host.resume_player();
        }
    }

    /// Shared CD controls (`readonly controls` in TS).
    pub fn controls(&self) -> &MusicControls {
        &self.controls
    }

    /// Current gain (`get volume()` in TS).
    pub fn volume(&self) -> f64 {
        self.gain
    }

    /// `set volume`: finite non-negative only (`RangeError` in TS).
    pub fn set_volume(&mut self, value: f64) -> Result<(), String> {
        if !value.is_finite() || value < 0.0 {
            return Err("Invalid music volume".to_string());
        }
        self.gain = value;
        if self.current.is_some() {
            self.host.set_player_volume(value);
        }
        Ok(())
    }

    /// Whether a soundtrack source is selected.
    pub fn has_source(&self) -> bool {
        self.current.is_some()
    }

    /// `select` in TS: same content+bank keeps playback state but
    /// refreshes fallback (a later selection may supply or
    /// withdraw it); otherwise stop and select fresh. The seam
    /// carries no bank identity, so content equality is the
    /// keep-playing test here.
    pub fn select(&mut self, source: MusicSource, has_fallback: bool) {
        if let Some(current) = &mut self.current {
            if current.source.content == source.content {
                current.source = source;
                current.has_fallback = has_fallback;
                return;
            }
        }
        self.stop();
        self.paused = false;
        self.host.set_player_volume(self.gain);
        self.current = Some(CurrentMusic {
            source,
            has_fallback,
            track: String::new(),
            looping: false,
            authored_cue: String::new(),
        });
    }

    /// `stop` in TS: retire playback and the selected content.
    pub fn stop(&mut self) {
        self.stop_playback(PlaybackReason::Source);
        self.current = None;
    }

    /// `stopPlayback` in TS: manual keeps the authored cue; source
    /// clears it.
    pub fn stop_playback(&mut self, reason: PlaybackReason) {
        self.automatic = None;
        if reason == PlaybackReason::Source {
            if let Some(current) = &mut self.current {
                current.authored_cue.clear();
            }
        }
        self.request += 1;
        self.playing = false;
        self.playing_track = None;
        self.host.stop_world_music();
    }

    /// Invalidate pending opens (`invalidatePending` in TS).
    pub fn invalidate_pending(&mut self) {
        self.request += 1;
    }

    /// `music <intro> [loop]` console command.
    pub fn music_command(&mut self, args: &[&str]) -> String {
        if args.is_empty() || args.len() > 2 || args.iter().any(|value| value.trim().is_empty()) {
            return "music <intro> [loop]\n".to_string();
        }
        if self.current.is_none() {
            return "No soundtrack source selected.\n".to_string();
        }
        self.automatic = None;
        let cue = args
            .iter()
            .map(|arg| music_file_cue(arg))
            .collect::<Vec<_>>()
            .join(" ");
        let looping = args.len() == 2;
        let _ = self.start_track(&cue, looping, false, true);
        String::new()
    }

    /// `cd` console command (`cdCommand` in TS).
    pub fn cd_command(&mut self, args: &[&str]) -> String {
        let command = args.first().map(|arg| arg.to_ascii_lowercase());
        let Some(command) = command else {
            return String::new();
        };
        match command.as_str() {
            "close" | "eject" => {
                return format!(
                    "cd {command}: disc tray operations are unavailable with file-backed music.\n"
                );
            }
            "info" => {
                let mut out = String::new();
                if !self.controls.enabled {
                    out.push_str("CD music is disabled.\n");
                } else if self.playing {
                    let track = self
                        .current
                        .as_ref()
                        .map(|c| c.track.as_str())
                        .unwrap_or("");
                    let track = match self.playing_track {
                        Some(mapped) if mapped.to_string() != track => {
                            format!("{track} (mapped to {mapped})")
                        }
                        _ => track.to_string(),
                    };
                    let lead = if self.paused { "Paused" } else { "Currently" };
                    let state = if self.current.as_ref().is_some_and(|c| c.looping) {
                        "looping"
                    } else {
                        "playing"
                    };
                    out.push_str(&format!("{lead} {state} track {track}\n"));
                } else {
                    out.push_str("Not playing.\n");
                }
                out.push_str(&format!("Volume is {}\n", self.gain));
                return out;
            }
            "on" => {
                self.controls.enabled = true;
                return String::new();
            }
            "off" => {
                self.stop_playback(PlaybackReason::Manual);
                self.controls.enabled = false;
                return String::new();
            }
            "stop" | "reset" => {
                self.stop_playback(PlaybackReason::Manual);
                if command == "reset" {
                    self.controls.reset();
                }
                return String::new();
            }
            "remap" => {
                if args.len() == 1 {
                    let mut out = String::new();
                    for (index, track) in self.controls.remapped_tracks().iter().enumerate() {
                        if *track != (index as i64) + 1 {
                            out.push_str(&format!("  {} -> {}\n", index + 1, track));
                        }
                    }
                    return out;
                }
                let tracks: Vec<i64> = args[1..]
                    .iter()
                    .map(|value| {
                        if value.chars().all(|c| c.is_ascii_digit()) && !value.is_empty() {
                            value.parse::<i64>().unwrap_or(-1)
                        } else {
                            -1
                        }
                    })
                    .collect();
                if tracks.len() > 99 || tracks.iter().any(|track| !(0..=255).contains(track)) {
                    return "cd remap requires at most 99 track numbers from 0 through 255.\n"
                        .to_string();
                }
                let _ = self.controls.set_remap(&tracks);
                return String::new();
            }
            _ => {}
        }
        // TS order: the no-source gate precedes play/loop argument
        // validation and pause/resume; pause/resume stay silent
        // with no source selected.
        if self.current.is_none() {
            if command != "pause" && command != "resume" {
                return "No soundtrack source selected.\n".to_string();
            }
            return String::new();
        }
        match command.as_str() {
            "play" | "loop" => {
                let argument = args.get(1).copied().unwrap_or("");
                let track: i64 =
                    if argument.chars().all(|c| c.is_ascii_digit()) && !argument.is_empty() {
                        argument.parse().unwrap_or(0)
                    } else {
                        0
                    };
                if args.len() != 2 || !(1..=255).contains(&track) {
                    return format!("cd {command} <track 1..255>\n");
                }
                self.automatic = None;
                self.start_track(&track.to_string(), command == "loop", true, true);
                String::new()
            }
            "pause" => {
                self.pause();
                String::new()
            }
            "resume" => {
                self.resume();
                String::new()
            }
            _ => format!("Unknown cd command: {command}.\n"),
        }
    }

    /// `play` in TS: select, dedup authored cues, stop on empty,
    /// arm the automatic bag, start the track.
    pub fn play(
        &mut self,
        source: MusicSource,
        track: &str,
        has_fallback: bool,
        playlist: Option<(bool, Vec<String>)>,
    ) -> PlayOutcome {
        self.select(source.clone(), has_fallback);
        let selected = track.trim().to_string();
        if let (Some((_, _)), Some(current)) = (&playlist, self.current.as_ref()) {
            if current.authored_cue == selected && self.automatic.is_none() {
                return PlayOutcome::SkippedSameCue;
            }
        }
        if let Some(current) = &mut self.current {
            current.authored_cue = selected.clone();
        }
        if selected.is_empty() || selected == "0" {
            self.automatic = None;
            self.request += 1;
            self.playing = false;
            self.playing_track = None;
            self.host.stop_world_music();
            return PlayOutcome::SkippedEmpty;
        }
        if self.current.is_none() {
            return PlayOutcome::NoSource;
        }
        let shuffle = source.family == "q2"
            && playlist
                .as_ref()
                .is_some_and(|(shuffle, tracks)| *shuffle && !tracks.is_empty());
        if let Some(automatic) = &self.automatic {
            if automatic.cue == selected && automatic.shuffle == shuffle && self.playing {
                return PlayOutcome::SkippedSameCue;
            }
        }
        let tracks = playlist.map(|(_, tracks)| tracks).unwrap_or_default();
        self.automatic = Some(AutomaticMusic {
            cue: selected.clone(),
            tracks,
            bag: Vec::new(),
            shuffle,
            completed: self.completed,
        });
        if shuffle {
            self.next_automatic_track()
        } else {
            self.start_track(&selected, true, false, true)
        }
    }

    /// `playTracks` in TS (intro/loop pair).
    pub fn play_tracks(
        &mut self,
        source: MusicSource,
        intro: &str,
        loop_: &str,
        active: bool,
    ) -> PlayOutcome {
        if !active {
            return PlayOutcome::SkippedEmpty;
        }
        self.select(source, false);
        self.automatic = None;
        if let Some(current) = &mut self.current {
            current.authored_cue.clear();
        }
        if intro.is_empty() {
            self.request += 1;
            self.playing = false;
            self.playing_track = None;
            self.host.stop_world_music();
            return PlayOutcome::SkippedEmpty;
        }
        let cue = if loop_.is_empty() {
            music_file_cue(intro)
        } else {
            format!("{} {}", music_file_cue(intro), music_file_cue(loop_))
        };
        self.start_track(&cue, true, false, true)
    }

    /// One shuffle-bag step (`nextAutomaticTrack` in TS): refill
    /// an empty bag, then keep shifting tracks until one starts
    /// playing (unavailable tracks are skipped, not fatal). The
    /// TS `this.automatic === automatic` identity guard has no
    /// sync analogue: the seam cannot re-enter the host.
    pub fn next_automatic_track(&mut self) -> PlayOutcome {
        if self.automatic.is_none() || self.current.is_none() {
            return PlayOutcome::Noop;
        }
        if self.automatic.as_ref().is_some_and(|a| a.bag.is_empty()) {
            let tracks: Vec<String> = self
                .automatic
                .as_ref()
                .map(|a| a.tracks.clone())
                .unwrap_or_default();
            let track_refs: Vec<&str> = tracks.iter().map(|t| t.as_str()).collect();
            let previous = self
                .current
                .as_ref()
                .map(|current| current.track.clone())
                .unwrap_or_default();
            // Deterministic default stream; the advanced state is
            // kept so successive bags do not repeat one shuffle.
            let state = std::cell::Cell::new(self.random_seed.max(1));
            let bag = shuffled_tracks(&track_refs, &previous, || {
                let mut x = state.get();
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                state.set(x);
                (x & 0xffff) as f64 / 65536.0
            });
            self.random_seed = state.get();
            if let Some(automatic) = &mut self.automatic {
                automatic.bag = bag;
            }
        }
        let mut outcome = PlayOutcome::Noop;
        while self.controls.enabled {
            let Some(automatic) = &mut self.automatic else {
                break;
            };
            if automatic.bag.is_empty() {
                break;
            }
            let track = automatic.bag.remove(0);
            let cue = music_file_cue(&track);
            outcome = self.start_track(&cue, false, false, true);
            if self.playing {
                return PlayOutcome::Started;
            }
        }
        outcome
    }

    /// `updateAutomatic` in TS: shuffle on/off transitions and
    /// completion-driven bag refills.
    pub fn update_automatic(
        &mut self,
        shuffle: bool,
        completed: u64,
        playing: bool,
        paused: bool,
    ) -> AutomaticOutcome {
        if self.automatic.is_none()
            || self.current.is_none()
            || !self.controls.enabled
            || paused
            || self.paused
        {
            return AutomaticOutcome::Noop;
        }
        let family_q2 = self
            .current
            .as_ref()
            .is_some_and(|current| current.source.family == "q2");
        let enabled = family_q2
            && shuffle
            && self
                .automatic
                .as_ref()
                .is_some_and(|a| !a.tracks.is_empty());
        let (flip, refill) = {
            let automatic = self.automatic.as_mut().expect("checked above");
            let flip = enabled != automatic.shuffle;
            if flip {
                automatic.shuffle = enabled;
                automatic.completed = completed;
            }
            (flip, enabled && !flip && automatic.completed != completed)
        };
        if flip && enabled {
            self.next_automatic_track();
            return AutomaticOutcome::Started;
        }
        if flip && !enabled {
            let cue = self.automatic.as_ref().expect("checked").cue.clone();
            self.start_track(&cue, true, false, true);
            return AutomaticOutcome::Started;
        }
        if refill {
            if let Some(automatic) = &mut self.automatic {
                automatic.completed = completed;
            }
            let _ = playing;
            self.next_automatic_track();
            return AutomaticOutcome::Started;
        }
        AutomaticOutcome::Noop
    }

    /// Record a completed play for `update_automatic` watchers.
    pub fn record_completed_play(&mut self) {
        self.completed += 1;
    }

    /// `startTrack` in TS: numeric vs intro/loop selection, remap,
    /// dedup, fallback retry, and the engine attach.
    pub fn start_track(
        &mut self,
        selected: &str,
        looping: bool,
        numbered: bool,
        active: bool,
    ) -> PlayOutcome {
        if self.current.is_none() || !self.controls.enabled || !active {
            return PlayOutcome::Noop;
        }
        let (content, family, edition, campaign, has_fallback) = {
            let current = self.current.as_ref().expect("checked above");
            (
                current.source.content.clone(),
                current.source.family.clone(),
                current.source.edition.clone(),
                current.source.campaign.clone(),
                current.has_fallback,
            )
        };
        let bare = {
            let lower = selected.to_ascii_lowercase();
            if lower.ends_with(".ogg") || lower.ends_with(".wav") {
                selected[..selected.len() - 4].to_string()
            } else {
                selected.to_string()
            }
        };
        let numeric = bare.chars().all(|c| c.is_ascii_digit())
            && !bare.is_empty()
            && (family != "q3" || numbered);
        // TS `mapped`: the Q2 soundtrack remap (disc profiles pass
        // through). A digit string beyond `i64` is the TS
        // out-of-range `Number(bare)` that `CdMusic.play` rejects.
        let parsed: Option<i64> = if numeric { bare.parse().ok() } else { None };
        let invalid_numeric = numeric && parsed.is_none();
        let mapped: Option<i64> = parsed.map(|number| {
            if family == "q2" {
                remap_q2_music_track(number, edition == "rerelease", &campaign)
            } else {
                number
            }
        });
        {
            let current = self.current.as_ref().expect("checked above");
            if !invalid_numeric
                && current.track == selected
                && current.looping == looping
                && self.playing
                && mapped.is_none_or(|track| {
                    self.playing_track == Some(self.controls.mapped_track(track))
                })
            {
                return PlayOutcome::SkippedSameCue;
            }
        }
        // `clearPlayback` + `current.track/looping` assignment +
        // engine attach, in TS order. The captured `request`
        // guards the async TS opens; sync seam calls cannot be
        // invalidated mid-open, so it is bookkeeping only here.
        self.request += 1;
        let _request = self.request;
        self.playing = false;
        self.playing_track = None;
        self.host.stop_world_music();
        if let Some(current) = &mut self.current {
            current.track = selected.to_string();
            current.looping = looping;
        }
        self.host.attach_world_player();
        if numeric {
            let Some(track) = mapped.filter(|track| (0..=255).contains(track)) else {
                // TS `CdMusic.play` throws `RangeError` here (no
                // unavailable print, no fallback retry).
                return PlayOutcome::Unavailable;
            };
            let mut played = self.cd_play(track, MusicTier::Primary);
            if !played && has_fallback && family != "q3" {
                played = self.cd_play(track, MusicTier::Fallback);
            }
            if played {
                self.playing = true;
                return PlayOutcome::Started;
            }
            let message = format!("Music unavailable: {content}/{selected}\n");
            self.host.print(&message);
            return PlayOutcome::Unavailable;
        }
        let tokens = music_cue_tokens(selected);
        let intro_name = tokens.first().cloned().unwrap_or_default();
        let loop_name = tokens.get(1).cloned();
        let intro_ok = self.open_intro(&intro_name, &family, has_fallback);
        if !intro_ok {
            let message = format!("Music unavailable: {content}/{intro_name}\n");
            self.host.print(&message);
            return PlayOutcome::Unavailable;
        }
        let loop_present = looping
            && match &loop_name {
                None => true,
                Some(name) if name.is_empty() || *name == intro_name => true,
                Some(name) => self.open_intro(name, &family, has_fallback),
            };
        if let Some(current) = &mut self.current {
            current.looping = loop_present;
        }
        self.paused = false;
        self.playing = true;
        PlayOutcome::Started
    }

    /// `CdMusic.play` in `src/audio/music.ts`, against one open
    /// tier: CD remap precedes the zero-padded candidate search.
    /// A track remapped below 1 never opens. Success records the
    /// remapped playing track and clears the pause (`player.start`).
    fn cd_play(&mut self, track: i64, tier: MusicTier) -> bool {
        if !self.controls.enabled {
            return false;
        }
        let mapped = self.controls.mapped_track(track);
        if mapped < 1 {
            return false;
        }
        if self.playing_track == Some(mapped) && self.playing {
            return true;
        }
        self.playing = false;
        self.playing_track = None;
        let number = format!("{mapped:02}");
        let candidates = [
            format!("music/{number}.ogg"),
            format!("music/track{number}.ogg"),
            format!("music/{number}.wav"),
            format!("music/track{number}.wav"),
        ];
        for candidate in &candidates {
            if self.host.open_music(tier, candidate) {
                self.paused = false;
                self.playing_track = Some(mapped);
                return true;
            }
        }
        false
    }

    /// Open one intro/loop name through the primary and fallback tiers.
    fn open_intro(&mut self, name: &str, family: &str, has_fallback: bool) -> bool {
        let normalized = name.replace('\\', "/");
        let path = if normalized.starts_with("music/") {
            normalized.clone()
        } else {
            format!("music/{normalized}")
        };
        let lower = path.to_ascii_lowercase();
        let has_ext = lower.ends_with(".wav") || lower.ends_with(".ogg");
        let candidates: Vec<String> = if has_ext {
            vec![path.clone()]
        } else if family == "q3" {
            vec![format!("{path}.wav"), format!("{path}.ogg")]
        } else {
            vec![format!("{path}.ogg"), format!("{path}.wav")]
        };
        for candidate in &candidates {
            if self.host.open_music(MusicTier::Primary, candidate) {
                return true;
            }
        }
        if has_fallback && family != "q3" {
            for candidate in &candidates {
                if self.host.open_music(MusicTier::Fallback, candidate) {
                    return true;
                }
            }
        }
        false
    }

    /// World music track passthrough (`worldMusicTrack` in TS).
    pub fn world_music_track(
        music: Option<&str>,
        sounds: Option<&str>,
        family: &str,
        rerelease: bool,
    ) -> String {
        world_music_track(music, sounds, family, rerelease)
    }
}

/// Cue tokenizer mirroring TS
/// `selected.match(/"[^"]*"|\S+/g)?.map(t => t.replace(/^"|"$/g, ""))`:
/// a quoted span (which may contain whitespace) is one token,
/// then one leading and one trailing quote are stripped.
fn music_cue_tokens(selected: &str) -> Vec<String> {
    let chars: Vec<char> = selected.chars().collect();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if chars[index].is_whitespace() {
            index += 1;
            continue;
        }
        let start = index;
        if chars[index] == '"' {
            if let Some(close) = chars[start + 1..].iter().position(|c| *c == '"') {
                index = start + close + 2;
            } else {
                while index < chars.len() && !chars[index].is_whitespace() {
                    index += 1;
                }
            }
        } else {
            while index < chars.len() && !chars[index].is_whitespace() {
                index += 1;
            }
        }
        let mut token: String = chars[start..index].iter().collect();
        if let Some(stripped) = token.strip_prefix('"') {
            token = stripped.to_string();
        }
        if let Some(stripped) = token.strip_suffix('"') {
            token = stripped.to_string();
        }
        tokens.push(token);
    }
    tokens
}
