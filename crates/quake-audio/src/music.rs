// SPDX-License-Identifier: GPL-2.0-or-later
//! Music playback: intro/loop selection, CD track remapping and Q2 soundtrack
//! profiles (port of `src/audio/music.ts`). All volume math is f64 with
//! `Math.fround` at the same points as TS. The async `CdMusic::play`
//! candidate search is a synchronous sequential loop over an `open` closure;
//! the request-invalidation race branches are kept but untriggerable
//! synchronously (noted, untested). Fractional track inputs are
//! unrepresentable in the i64 parameters (pinned as literals in tests).

use crate::streams::{MemoryPcmStream, RawAudioStream, StreamPcm, StreamSamples};
use crate::types::{fround, SoundFamily};
use crate::wav::PcmSound;
use std::cell::RefCell;
use std::rc::Rc;

/// `PcmStream` in `audio/streams.ts`: chunked PCM with seek and close.
pub trait PcmStream {
    fn sample_rate(&self) -> u32;
    fn channels(&self) -> u16;
    fn frame_count(&self) -> usize;
    fn position_frames(&self) -> usize;
    fn read(&mut self, max_frames: i64) -> Result<Option<PcmSound>, String>;
    fn seek(&mut self, frame: i64) -> Result<(), String>;
    fn close(&mut self);
    /// Object identity (`===`/`!==` in TS) for intro/loop sharing.
    fn stream_identity(&self) -> *const () {
        std::ptr::null()
    }
}

impl PcmStream for MemoryPcmStream {
    fn sample_rate(&self) -> u32 {
        MemoryPcmStream::sample_rate(self)
    }

    fn channels(&self) -> u16 {
        MemoryPcmStream::channels(self)
    }

    fn frame_count(&self) -> usize {
        MemoryPcmStream::frame_count(self)
    }

    fn position_frames(&self) -> usize {
        MemoryPcmStream::position_frames(self)
    }

    fn read(&mut self, max_frames: i64) -> Result<Option<PcmSound>, String> {
        MemoryPcmStream::read(self, max_frames)
    }

    fn seek(&mut self, frame: i64) -> Result<(), String> {
        MemoryPcmStream::seek(self, frame)
    }

    fn close(&mut self) {
        MemoryPcmStream::close(self)
    }

    fn stream_identity(&self) -> *const () {
        self as *const Self as *const ()
    }
}

pub type BoxStream = Box<dyn PcmStream>;

/// Two handles over one stream object (TS intro==loop), so `start` can pass
/// the same decoder as both intro and loop.
#[derive(Clone)]
pub struct SharedStream(pub Rc<RefCell<BoxStream>>);

impl SharedStream {
    pub fn new(stream: BoxStream) -> Self {
        Self(Rc::new(RefCell::new(stream)))
    }
}

impl PcmStream for SharedStream {
    fn sample_rate(&self) -> u32 {
        self.0.borrow().sample_rate()
    }

    fn channels(&self) -> u16 {
        self.0.borrow().channels()
    }

    fn frame_count(&self) -> usize {
        self.0.borrow().frame_count()
    }

    fn position_frames(&self) -> usize {
        self.0.borrow().position_frames()
    }

    fn read(&mut self, max_frames: i64) -> Result<Option<PcmSound>, String> {
        self.0.borrow_mut().read(max_frames)
    }

    fn seek(&mut self, frame: i64) -> Result<(), String> {
        self.0.borrow_mut().seek(frame)
    }

    fn close(&mut self) {
        self.0.borrow_mut().close()
    }

    fn stream_identity(&self) -> *const () {
        Rc::as_ptr(&self.0) as *const ()
    }
}

fn same_stream(a: &BoxStream, b: &BoxStream) -> bool {
    let (identity_a, identity_b) = (a.stream_identity(), b.stream_identity());
    !identity_a.is_null() && identity_a == identity_b
}

/// `MusicVolumeMode` in `audio/music.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MusicVolumeMode {
    Source,
    Immediate,
}

/// `MusicControls` in `audio/music.ts`.
pub struct MusicControls {
    pub enabled: bool,
    remap: [i64; 100],
}

impl MusicControls {
    pub fn new() -> Self {
        let mut remap = [0i64; 100];
        for (index, slot) in remap.iter_mut().enumerate() {
            *slot = index as i64;
        }
        Self {
            enabled: true,
            remap,
        }
    }

    pub fn remapped_tracks(&self) -> Vec<i64> {
        self.remap[1..].to_vec()
    }

    pub fn mapped_track(&self, track: i64) -> i64 {
        match self.remap.get(track as usize) {
            Some(mapped) => *mapped,
            None => track,
        }
    }

    pub fn set_remap(&mut self, tracks: &[i64]) -> Result<(), String> {
        if tracks.len() >= self.remap.len() {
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

/// `MusicPlayer` in `audio/music.ts`.
pub struct MusicPlayer {
    stream: Option<BoxStream>,
    pcm_stream: Option<BoxStream>,
    pcm: RawAudioStream,
    target_volume: f64,
    smoothed_volume: f64,
    pub paused: bool,
    /// Receives a decoder failure; the damaged track is stopped instead of
    /// ending the session.
    pub on_fault: Option<Box<dyn FnMut(String)>>,
    completions: i64,
    next_error: Option<String>,
    looped: bool,
    /// True after the intro has wrapped into the loop stream (TS `this.loop`
    /// stays set and the loop replays indefinitely).
    pub output_rate: i64,
    pub family: SoundFamily,
    pub volume_mode: MusicVolumeMode,
    pub controls: MusicControls,
}

impl MusicPlayer {
    pub fn new(output_rate: i64, family: SoundFamily, volume_mode: MusicVolumeMode) -> Self {
        Self {
            stream: None,
            pcm_stream: None,
            pcm: RawAudioStream::new(output_rate),
            target_volume: 0.25,
            smoothed_volume: fround(0.5),
            paused: false,
            on_fault: None,
            completions: 0,
            next_error: None,
            looped: false,
            output_rate,
            family,
            volume_mode,
            controls: MusicControls::new(),
        }
    }

    pub fn playing(&self) -> bool {
        self.stream.is_some()
    }

    pub fn source_position(&self) -> f64 {
        self.pcm.source_position()
    }

    pub fn completed_plays(&self) -> i64 {
        self.completions
    }

    pub fn volume(&self) -> f64 {
        if self.family == SoundFamily::Q3 && self.volume_mode == MusicVolumeMode::Source {
            self.smoothed_volume
        } else {
            self.target_volume
        }
    }

    pub fn set_volume(&mut self, value: f64) -> Result<(), String> {
        if !value.is_finite() || value < 0.0 {
            return Err("Invalid music volume".to_string());
        }
        self.target_volume = value;
        Ok(())
    }

    /// Called once by the presentation frame, matching Q3's source smoothing clock.
    pub fn update(&mut self) {
        if self.family == SoundFamily::Q3
            && self.volume_mode == MusicVolumeMode::Source
            && self.stream.is_some()
            && !self.paused
            && self.controls.enabled
        {
            self.smoothed_volume = fround(
                fround(self.smoothed_volume + fround(fround(self.target_volume) * 2.0)) / 4.0,
            );
        }
    }

    pub fn start(&mut self, intro: BoxStream, looping: Option<BoxStream>) {
        self.stop();
        self.stream = Some(intro);
        self.pcm_stream = looping;
        self.pcm = RawAudioStream::new(self.output_rate);
        self.paused = false;
        self.looped = false;
    }

    pub fn stop(&mut self) {
        let stream = self.stream.take();
        let looping = self.pcm_stream.take();
        let shared = match (&stream, &looping) {
            (Some(stream), Some(looping)) => same_stream(looping, stream),
            _ => false,
        };
        if let Some(mut stream) = stream {
            stream.close();
        }
        if !shared {
            if let Some(mut looping) = looping {
                looping.close();
            }
        }
    }

    pub fn mix(&mut self, frames: i64) -> Result<Vec<f64>, String> {
        if frames < 0 {
            return Err("length cannot be negative".to_string());
        }
        if !self.controls.enabled || self.paused || self.volume() <= 0.0 || self.stream.is_none() {
            return Ok(vec![0.0; (frames as usize) * 2]);
        }
        let volume = self.volume();
        let mut loop_ended = false;
        let Self {
            pcm,
            stream: stream_slot,
            pcm_stream: loop_slot,
            completions,
            next_error,
            looped,
            ..
        } = self;
        let mut refill = || -> Option<StreamPcm> {
            let stream = stream_slot.as_mut()?;
            let source_sample = stream.position_frames() as i64;
            let chunk = match stream.read(16384) {
                Ok(chunk) => chunk,
                Err(error) => {
                    *next_error = Some(error);
                    return None;
                }
            };
            if let Some(chunk) = chunk {
                return Some(StreamPcm {
                    samples: StreamSamples::I16(chunk.samples),
                    channels: chunk.channels,
                    sample_rate: i64::from(chunk.sample_rate),
                    source_sample,
                    reset_stream: false,
                });
            }
            // Intro exhausted. Without a loop the track ends (completion).
            let has_loop = loop_slot.is_some() || *looped;
            if !has_loop {
                if let Some(mut stream) = stream_slot.take() {
                    stream.close();
                }
                *completions += 1;
                return None;
            }
            // Swap to the loop stream (first wrap only), then replay from zero.
            let current = stream_slot.take().expect("stream present");
            if !*looped {
                let shared = loop_slot
                    .as_ref()
                    .is_some_and(|looping| same_stream(looping, &current));
                if !shared {
                    let mut current = current;
                    current.close();
                }
                *stream_slot = loop_slot.take();
                *looped = true;
            } else {
                *stream_slot = Some(current);
            }
            let loop_chunk = match stream_slot.as_mut() {
                Some(stream) => {
                    if let Err(error) = stream.seek(0) {
                        *next_error = Some(error);
                        return None;
                    }
                    match stream.read(16384) {
                        Ok(chunk) => chunk,
                        Err(error) => {
                            *next_error = Some(error);
                            return None;
                        }
                    }
                }
                None => None,
            };
            match loop_chunk {
                Some(chunk) => Some(StreamPcm {
                    samples: StreamSamples::I16(chunk.samples),
                    channels: chunk.channels,
                    sample_rate: i64::from(chunk.sample_rate),
                    source_sample: 0,
                    reset_stream: true,
                }),
                None => {
                    // Empty loop stream: TS stops the player and ends the
                    // refill; the partial mix output stands (no fault).
                    // Deferred: stop() runs after pcm.mix returns.
                    loop_ended = true;
                    None
                }
            }
        };
        let mixed = pcm.mix(frames, volume, Some(&mut refill));
        let fault = next_error.take();
        if loop_ended {
            self.stop();
            return mixed;
        }
        match (mixed, fault) {
            (Ok(output), None) => Ok(output),
            (result, fault) => {
                // TS catch: a throw from nextChunk (read/seek) or from
                // RawAudioStream.queue. Stop first, then report; silence.
                let error = fault.unwrap_or_else(|| match result {
                    Err(error) => error,
                    Ok(_) => unreachable!("fault path needs an error"),
                });
                self.stop();
                if let Some(on_fault) = self.on_fault.as_mut() {
                    on_fault(error);
                }
                Ok(vec![0.0; (frames as usize) * 2])
            }
        }
    }

    pub fn close(&mut self) {
        self.stop();
    }
}

/// `Q2SoundtrackProfile` in `audio/music.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2SoundtrackProfile {
    Disc,
    Remastered { campaign: String },
}

const XATRIX_TRACKS: [i64; 10] = [9, 13, 14, 7, 16, 2, 15, 3, 4, 18];

/// `remapQ2MusicTrack` in `audio/music.ts`.
pub fn remap_q2_music_track(track: i64, profile: &Q2SoundtrackProfile) -> Result<i64, String> {
    match profile {
        Q2SoundtrackProfile::Disc => Ok(track),
        Q2SoundtrackProfile::Remastered { campaign } => {
            if !(2..=11).contains(&track) {
                return Ok(track);
            }
            let game = campaign.to_lowercase();
            if game == "rogue" {
                return Ok(track + 10);
            }
            if game == "xatrix" {
                return match XATRIX_TRACKS.get((track - 2) as usize) {
                    Some(remapped) => Ok(*remapped),
                    None => Err("Expansion soundtrack index outside CD range".to_string()),
                };
            }
            Ok(track)
        }
    }
}

/// `CdMusic` in `audio/music.ts`: sequential candidate search over an `open`
/// callback. The async race branches (`request != this.request`) cannot be
/// triggered synchronously and are kept untested.
pub struct CdMusic {
    track: Option<i64>,
    request: u64,
    pub player: MusicPlayer,
}

impl CdMusic {
    pub fn new(player: MusicPlayer) -> Self {
        Self {
            track: None,
            request: 0,
            player,
        }
    }

    pub fn enabled(&self) -> bool {
        self.player.controls.enabled
    }

    pub fn set_enabled(&mut self, value: bool) {
        self.player.controls.enabled = value;
    }

    pub fn playing_track(&self) -> Option<i64> {
        self.track
    }

    pub fn remapped_tracks(&self) -> Vec<i64> {
        self.player.controls.remapped_tracks()
    }

    pub fn set_remap(&mut self, tracks: &[i64]) -> Result<(), String> {
        self.player.controls.set_remap(tracks)
    }

    pub fn reset(&mut self) {
        self.stop();
        self.player.controls.reset();
    }

    pub fn play(
        &mut self,
        track: i64,
        looping: bool,
        open: &mut dyn FnMut(&str) -> Option<BoxStream>,
    ) -> Result<bool, String> {
        if !self.enabled() {
            return Ok(false);
        }
        if !(0..=255).contains(&track) {
            return Err("Invalid CD track".to_string());
        }
        let mapped = self.player.controls.mapped_track(track);
        if mapped < 1 {
            return Ok(false);
        }
        if self.track == Some(mapped) && self.player.playing() {
            return Ok(true);
        }
        self.request += 1;
        let request = self.request;
        self.player.stop();
        self.track = None;
        let number = format!("{mapped:02}");
        let candidates = [
            format!("music/{number}.ogg"),
            format!("music/track{number}.ogg"),
            format!("music/{number}.wav"),
            format!("music/track{number}.wav"),
        ];
        for path in &candidates {
            let stream = open(path);
            if request != self.request || !self.enabled() {
                if let Some(mut stream) = stream {
                    stream.close();
                }
                return Ok(false);
            }
            if let Some(stream) = stream {
                // The same stream instance serves as intro and loop (TS aliasing).
                let shared = SharedStream::new(stream);
                let intro: BoxStream = Box::new(shared.clone());
                let looping_stream = if looping {
                    Some(Box::new(shared) as BoxStream)
                } else {
                    None
                };
                self.player.start(intro, looping_stream);
                self.track = Some(mapped);
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn pause(&mut self) {
        self.player.paused = true;
    }

    pub fn resume(&mut self) {
        if self.enabled() {
            self.player.paused = false;
        }
    }

    pub fn invalidate_pending(&mut self) {
        self.request += 1;
    }

    pub fn stop(&mut self) {
        self.request += 1;
        self.player.stop();
        self.track = None;
    }

    pub fn close(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests;
