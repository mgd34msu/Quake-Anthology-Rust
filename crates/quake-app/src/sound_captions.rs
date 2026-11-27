// NEEDS-LIB-REGISTRATION: pub mod sound_captions; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Seat sound caption timing.
//!
//! Ports `src/app/bootstrap/sound-captions.ts` (`SeatSoundCaptions`):
//! the per-voice tracking class that follows the actual per-seat
//! mixer voice (including replacement), lazily prepares
//! source-authored sidecars, and projects active captions onto the
//! mixer clock. Pure timing kernels stay as free functions; the
//! caption cache key and retirement kernel live in `scores.rs` and
//! are reused here. Per-catalog timelines are `SeatMediaCaptions`
//! from `quake-core`.
//!
//! The TS is async and observes `UnifiedAudio` directly. The Rust
//! version is synchronous and host-driven: the host forwards voice
//! events plus the current `voiceClock` sample, samples the
//! language per voice, and serves sidecar text per mount content.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use quake_contracts::identity::SeatId;
use quake_core::caption_timeline::{ActiveCaption, CaptionKind, CaptionPreferences};
use quake_core::media_captions::{CaptionPlaybackState, CinematicStatus, SeatMediaCaptions};

use crate::scores::{caption_key, voice_retired};

/// Caption source time in milliseconds:
/// `sourceOffsetSeconds * 1000 + (now - voiceStart) * 1000 / sampleRate`.
pub fn caption_source_time_ms(
    source_offset_seconds: f64,
    output_sample: i64,
    voice_output_sample: i64,
    sample_rate: f64,
) -> f64 {
    source_offset_seconds * 1000.0
        + ((output_sample - voice_output_sample) as f64 * 1000.0) / sample_rate
}

/// Voice caption window: started and not yet stopped.
pub fn caption_voice_active(
    output_sample: i64,
    voice_output_sample: i64,
    stop_sample: Option<i64>,
) -> bool {
    output_sample >= voice_output_sample && stop_sample.is_none_or(|stop| output_sample < stop)
}

/// Caption status from the mixer clock.
pub fn caption_status(paused: bool) -> &'static str {
    if paused {
        "paused"
    } else {
        "playing"
    }
}

/// `prepare` freshness check: a voice still needs captions when it
/// has none or its language differs from the current one
/// (`voice.captions !== null && voice.language === language` skips).
pub fn caption_needs_prepare(
    has_captions: bool,
    voice_language: &str,
    current_language: &str,
) -> bool {
    !(has_captions && voice_language == current_language)
}

/// Warning for an unreadable or malformed sidecar:
/// `Sound captions for {path} unavailable: {error}\n`.
pub fn caption_unavailable_message(requested_path: &str, error: &str) -> String {
    format!("Sound captions for {requested_path} unavailable: {error}\n")
}

/// Source reference carried by a started voice
/// (`ResolvedResourceReference` in TS, reduced to the two fields
/// this tracker reads: the requested path and the mount content).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoundReference {
    pub content: String,
    pub requested_path: String,
}

/// Voice event observed for one seat (`AudioVoiceEvent` in TS:
/// the mixer event plus its seat).
#[derive(Clone, Debug)]
pub enum SeatVoiceEvent {
    Started {
        seat: SeatId,
        voice_id: u64,
        output_sample: i64,
        sample_rate: f64,
        source_offset_seconds: f64,
        reference: Option<SoundReference>,
    },
    Stopped {
        seat: SeatId,
        voice_id: u64,
        output_sample: i64,
    },
}

#[derive(Clone, Debug)]
struct CaptionVoice {
    voice_output_sample: i64,
    sample_rate: f64,
    source_offset_seconds: f64,
    reference: Option<SoundReference>,
    catalog_key: Option<String>,
    language: String,
    stop_sample: Option<i64>,
}

/// `SeatSoundCaptions` in `src/app/bootstrap/sound-captions.ts`.
pub struct SeatSoundCaptions {
    seat: SeatId,
    localize: Rc<dyn Fn(&str, &[String]) -> String>,
    voices: BTreeMap<u64, CaptionVoice>,
    catalogs: HashMap<String, SeatMediaCaptions>,
    closed: bool,
}

impl SeatSoundCaptions {
    /// Construct with the seat this tracker follows and the
    /// localizer shared by every lazily created catalog. The
    /// localizer stands in for the TS per-catalog
    /// `LocalizationCatalog` (an identity closure reproduces the
    /// empty-table fallback).
    pub fn new(seat: SeatId, localize: Rc<dyn Fn(&str, &[String]) -> String>) -> Self {
        Self {
            seat,
            localize,
            voices: BTreeMap::new(),
            catalogs: HashMap::new(),
            closed: false,
        }
    }

    /// Whether `close` has run.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Forward one mixer voice event. Events for other seats are
    /// ignored. `current_output_sample` is the `voiceClock`
    /// sample used for the retirement sweep after a stop (the TS
    /// reads `audio.voiceClock.outputSample` there, since
    /// `prepare()` is not called under a QVM cgame).
    pub fn on_voice_event(&mut self, event: &SeatVoiceEvent, current_output_sample: i64) {
        if self.closed {
            return;
        }
        match event {
            SeatVoiceEvent::Started {
                seat,
                voice_id,
                output_sample,
                sample_rate,
                source_offset_seconds,
                reference,
            } => {
                if !seat.equals(&self.seat) {
                    return;
                }
                // Replacement: a restarted voice id overwrites the
                // old entry (TS `Map.set`).
                self.voices.insert(
                    *voice_id,
                    CaptionVoice {
                        voice_output_sample: *output_sample,
                        sample_rate: *sample_rate,
                        source_offset_seconds: *source_offset_seconds,
                        reference: reference.clone(),
                        catalog_key: None,
                        language: String::new(),
                        stop_sample: None,
                    },
                );
            }
            SeatVoiceEvent::Stopped {
                seat,
                voice_id,
                output_sample,
            } => {
                if !seat.equals(&self.seat) {
                    return;
                }
                if let Some(voice) = self.voices.get_mut(voice_id) {
                    voice.stop_sample = Some(*output_sample);
                }
                self.retire_finished(current_output_sample);
            }
        }
    }

    /// Retire every voice whose stop sample has been reached
    /// (`outputSample >= stopSample`).
    pub fn retire_finished(&mut self, output_sample: i64) {
        self.voices.retain(|_, voice| match voice.stop_sample {
            Some(stop) => !voice_retired(output_sample, stop),
            None => true,
        });
    }

    /// Prepare sidecars for tracked voices. `output_sample` is the
    /// `voiceClock` sample, `language` samples the current
    /// language per voice, `open` serves sidecar text for
    /// `(content, path)` (TS `mounts.open(path)` per voice
    /// content), and `warn` receives the unavailable message when
    /// a sidecar is malformed. This is the synchronous counterpart
    /// of the async TS loop.
    pub fn prepare(
        &mut self,
        output_sample: i64,
        language: &dyn Fn() -> String,
        open: &dyn Fn(&str, &str) -> Option<String>,
        warn: &dyn Fn(String),
    ) {
        if self.closed {
            return;
        }
        self.retire_finished(output_sample);
        let ids: Vec<u64> = self.voices.keys().copied().collect();
        for id in ids {
            // Snapshot first: the catalog borrow below must not
            // alias the voice map.
            let Some(voice) = self.voices.get(&id).cloned() else {
                continue;
            };
            if let Some(stop) = voice.stop_sample {
                if voice_retired(output_sample, stop) {
                    self.voices.remove(&id);
                    continue;
                }
            }
            let Some(reference) = voice.reference.clone() else {
                continue;
            };
            let current_language = language();
            if !caption_needs_prepare(
                voice.catalog_key.is_some(),
                &voice.language,
                &current_language,
            ) {
                continue;
            }
            let key = caption_key(
                &reference.content,
                &reference.requested_path,
                &current_language,
            );
            if !self.catalogs.contains_key(&key) {
                let localize = Rc::clone(&self.localize);
                let boxed: Box<dyn Fn(&str, &[String]) -> String> =
                    Box::new(move |text, args| (localize)(text, args));
                let mut captions =
                    SeatMediaCaptions::new(self.seat.clone(), boxed, CaptionKind::Caption);
                let content = reference.content.clone();
                let read = |path: &str| open(&content, path);
                // The sidecar is optional: an unreadable or
                // malformed one leaves this sound without captions.
                if let Err(error) =
                    captions.prepare(&reference.requested_path, &current_language, &read)
                {
                    warn(caption_unavailable_message(
                        &reference.requested_path,
                        &error,
                    ));
                }
                self.catalogs.insert(key.clone(), captions);
            }
            if self.closed {
                continue;
            }
            if let Some(entry) = self.voices.get_mut(&id) {
                entry.catalog_key = Some(key);
                entry.language = current_language;
            }
        }
    }

    /// Active captions at `output_sample`: every tracked voice
    /// inside its window with a prepared catalog contributes its
    /// catalog's active cues at the projected source time.
    pub fn active(
        &mut self,
        output_sample: i64,
        paused: bool,
        preferences: CaptionPreferences,
    ) -> Vec<ActiveCaption> {
        if self.closed {
            return Vec::new();
        }
        let status = match caption_status(paused) {
            "paused" => CinematicStatus::Paused,
            _ => CinematicStatus::Playing,
        };
        let mut jobs: Vec<(String, String, i64)> = Vec::new();
        for voice in self.voices.values() {
            let Some(key) = &voice.catalog_key else {
                continue;
            };
            if !caption_voice_active(output_sample, voice.voice_output_sample, voice.stop_sample) {
                continue;
            }
            let Some(reference) = &voice.reference else {
                continue;
            };
            let source_ms = caption_source_time_ms(
                voice.source_offset_seconds,
                output_sample,
                voice.voice_output_sample,
                voice.sample_rate,
            ) as i64;
            jobs.push((key.clone(), reference.requested_path.clone(), source_ms));
        }
        let mut active = Vec::new();
        for (key, source, source_ms) in jobs {
            let Some(catalog) = self.catalogs.get_mut(&key) else {
                continue;
            };
            let state = CaptionPlaybackState {
                source,
                source_time_milliseconds: source_ms,
                status,
            };
            active.extend(catalog.active(&state, preferences));
        }
        active
    }

    /// `close` in TS: mark closed, clear every catalog, and drop
    /// voices and catalogs.
    pub fn close(&mut self) {
        self.closed = true;
        for captions in self.catalogs.values_mut() {
            captions.clear();
        }
        self.catalogs.clear();
        self.voices.clear();
    }
}
