// SPDX-License-Identifier: GPL-2.0-or-later
//! Caption timeline.
//! Port of `src/text/captions.ts` (`CaptionTimeline`): cue storage with
//! preference filtering and localized active-at queries. Playback
//! supplies the paused/seekable logical clock; no wall clock is used.
//!
//! The TS holds a `LocalizationCatalog` and checks the seat against it.
//! The Rust catalog carries no seat, so localization is the caller-
//! supplied `localize` closure (typically `localize` over a catalog
//! `find`) and no seat check is possible here.

use std::collections::BTreeMap;

use quake_contracts::identity::SeatId;

/// Caption cue kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptionKind {
    Subtitle,
    Caption,
}

/// `CaptionCue` in `src/text/captions.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct CaptionCue {
    pub id: String,
    pub kind: CaptionKind,
    pub start_milliseconds: i64,
    pub duration_milliseconds: i64,
    pub text: String,
    pub speaker: Option<String>,
    pub arguments: Vec<String>,
}

/// `ActiveCaption`: cue plus localized strings.
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveCaption {
    pub cue: CaptionCue,
    pub localized_text: String,
    pub localized_speaker: Option<String>,
}

/// `CaptionPreferences`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptionPreferences {
    pub subtitles: bool,
    pub sound_captions: bool,
    pub speakers: bool,
}

impl Default for CaptionPreferences {
    fn default() -> Self {
        Self {
            subtitles: true,
            sound_captions: true,
            speakers: true,
        }
    }
}

fn validate_cue(cue: &CaptionCue) -> Result<(), String> {
    if cue.id.is_empty()
        || cue.start_milliseconds < 0
        || cue.duration_milliseconds < 0
        || !cue
            .start_milliseconds
            .checked_add(cue.duration_milliseconds)
            .is_some()
    {
        return Err("Invalid caption cue interval".to_string());
    }
    Ok(())
}

/// `CaptionTimeline` in `src/text/captions.ts`.
pub struct CaptionTimeline {
    pub seat: SeatId,
    pub preferences: CaptionPreferences,
    cues: BTreeMap<String, CaptionCue>,
    localize: Box<dyn Fn(&str, &[String]) -> String>,
}

impl CaptionTimeline {
    pub fn new(seat: SeatId, localize: Box<dyn Fn(&str, &[String]) -> String>) -> Self {
        Self {
            seat,
            preferences: CaptionPreferences::default(),
            cues: BTreeMap::new(),
            localize,
        }
    }

    pub fn replace(&mut self, cues: Vec<CaptionCue>) -> Result<(), String> {
        for cue in &cues {
            validate_cue(cue)?;
        }
        self.cues.clear();
        for cue in cues {
            self.cues.insert(cue.id.clone(), cue);
        }
        Ok(())
    }

    pub fn add(&mut self, cue: CaptionCue) -> Result<(), String> {
        validate_cue(&cue)?;
        self.cues.insert(cue.id.clone(), cue);
        Ok(())
    }

    pub fn remove(&mut self, id: &str) -> bool {
        self.cues.remove(id).is_some()
    }

    pub fn clear(&mut self) {
        self.cues.clear();
    }

    pub fn active_at(&self, playback_time_milliseconds: i64) -> Result<Vec<ActiveCaption>, String> {
        let mut active = Vec::new();
        for cue in self.cues.values() {
            let enabled = match cue.kind {
                CaptionKind::Subtitle => self.preferences.subtitles,
                CaptionKind::Caption => self.preferences.sound_captions,
            };
            if !enabled {
                continue;
            }
            if playback_time_milliseconds < cue.start_milliseconds
                || playback_time_milliseconds >= cue.start_milliseconds + cue.duration_milliseconds
            {
                continue;
            }
            let localized_text = (self.localize)(&cue.text, &cue.arguments);
            let localized_speaker = match &cue.speaker {
                None | Some(_) if !self.preferences.speakers => None,
                Some(speaker) => Some((self.localize)(speaker, &[])),
                None => None,
            };
            active.push(ActiveCaption {
                cue: cue.clone(),
                localized_text,
                localized_speaker,
            });
        }
        active.sort_by_key(|entry| entry.cue.start_milliseconds);
        Ok(active)
    }
}
