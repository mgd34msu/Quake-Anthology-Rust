// SPDX-License-Identifier: GPL-2.0-or-later
//! Seat media captions.
//! Port of `src/text/media-captions.ts` (`SeatMediaCaptions`).
//!
//! The TS reads sidecar bytes asynchronously and decodes them with a
//! `TextDecoder`; the Rust version takes a synchronous text reader
//! (`path -> Option<String>`), so callers decode bytes themselves.
//! The TS `warn` skip-reason hook has no counterpart here (the Rust
//! subtitle parser skips invalid blocks silently) and is dropped.

use quake_contracts::identity::SeatId;

use crate::caption_timeline::{CaptionKind, CaptionPreferences, CaptionTimeline};
use crate::subtitle::{parse_subtitle_text, subtitle_paths};

/// `CinematicStatus` in `src/media/types.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CinematicStatus {
    Playing,
    Paused,
    Held,
    Ended,
    Stopped,
}

/// Playback state supplied by the cinematic player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptionPlaybackState {
    pub source: String,
    pub source_time_milliseconds: i64,
    pub status: CinematicStatus,
}

/// `SeatMediaCaptions` in `src/text/media-captions.ts`.
pub struct SeatMediaCaptions {
    timeline: CaptionTimeline,
    prepared: String,
    request: u64,
    live_request: String,
    kind: CaptionKind,
    live_language: Option<Box<dyn Fn() -> String>>,
    failed: Box<dyn Fn(String)>,
}

impl SeatMediaCaptions {
    pub fn new(
        seat: SeatId,
        localize: Box<dyn Fn(&str, &[String]) -> String>,
        kind: CaptionKind,
    ) -> Self {
        Self {
            timeline: CaptionTimeline::new(seat, localize),
            prepared: String::new(),
            request: 0,
            live_request: String::new(),
            kind,
            live_language: None,
            failed: Box::new(|_| {}),
        }
    }

    pub fn set_live_language(&mut self, read: Box<dyn Fn() -> String>, failed: Box<dyn Fn(String)>) {
        self.live_language = Some(read);
        self.failed = failed;
    }

    /// Synchronous `prepare`: walk `subtitlePaths` through `read` until
    /// the first sidecar hits, then install its cues with this seat's
    /// kind. No hit still marks the source/language prepared, as in TS.
    pub fn prepare(&mut self, source: &str, language: &str, read: &dyn Fn(&str) -> Option<String>) -> Result<(), String> {
        let key = format!("{source}:{language}");
        if key == self.prepared {
            return Ok(());
        }
        self.request += 1;
        let request = self.request;
        self.prepared.clear();
        self.timeline.clear();
        for path in subtitle_paths(source, language) {
            let Some(text) = read(&path) else {
                continue;
            };
            if request != self.request {
                return Ok(());
            }
            let cues = parse_subtitle_text(&text, &path)
                .into_iter()
                .map(|cue| crate::caption_timeline::CaptionCue {
                    id: cue.id,
                    kind: self.kind,
                    start_milliseconds: cue.start_milliseconds,
                    duration_milliseconds: cue.duration_milliseconds,
                    text: cue.text,
                    speaker: cue.speaker,
                    arguments: Vec::new(),
                })
                .collect();
            self.timeline.replace(cues)?;
            self.prepared = key;
            return Ok(());
        }
        self.prepared = key;
        Ok(())
    }

    pub fn active(&mut self, state: &CaptionPlaybackState, preferences: CaptionPreferences) -> Vec<crate::caption_timeline::ActiveCaption> {
        if let Some(read) = &self.live_language {
            let language = read();
            let key = format!("{}:{}", state.source, language);
            if key != self.prepared {
                if key != self.live_request {
                    self.live_request = key;
                    let source = state.source.clone();
                    // The TS fires `prepare` and routes a later failure to
                    // `failed`; the sync version reports immediately.
                    if let Err(error) = self.prepare(&source, &language, &|_| None) {
                        (self.failed)(error);
                    }
                }
                return Vec::new();
            }
        }
        self.timeline.preferences = preferences;
        if !self.prepared.starts_with(&format!("{}:", state.source))
            || state.status == CinematicStatus::Ended
            || state.status == CinematicStatus::Stopped
        {
            return Vec::new();
        }
        self.timeline.active_at(state.source_time_milliseconds).unwrap_or_default()
    }

    pub fn clear(&mut self) {
        self.request += 1;
        self.prepared.clear();
        self.live_request.clear();
        self.timeline.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    #[test]
    fn media_captions() {
        let owner = create_identity_owner("test");
        let mut captions = SeatMediaCaptions::new(owner.seat(0), Box::new(|text, _| text.to_string()), CaptionKind::Subtitle);
        let srt = "1\n00:00:01,000 --> 00:00:03,000\nHello\n";
        let read = |path: &str| if path == "movie.srt" { Some(srt.to_string()) } else { None };
        captions.prepare("movie", "english", &read).unwrap();
        let state = CaptionPlaybackState { source: "movie".to_string(), source_time_milliseconds: 1500, status: CinematicStatus::Playing };
        assert_eq!(captions.active(&state, CaptionPreferences::default()).len(), 1);
        let stopped = CaptionPlaybackState { status: CinematicStatus::Stopped, ..state.clone() };
        assert!(captions.active(&stopped, CaptionPreferences::default()).is_empty());
        let ended = CaptionPlaybackState { status: CinematicStatus::Ended, ..state.clone() };
        assert!(captions.active(&ended, CaptionPreferences::default()).is_empty());
        captions.clear();
        assert!(captions.active(&state, CaptionPreferences::default()).is_empty());
    }
}
