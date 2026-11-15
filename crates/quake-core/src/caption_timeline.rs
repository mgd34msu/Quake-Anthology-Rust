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
        Self { subtitles: true, sound_captions: true, speakers: true }
    }
}

fn validate_cue(cue: &CaptionCue) -> Result<(), String> {
    if cue.id.is_empty()
        || cue.start_milliseconds < 0
        || cue.duration_milliseconds < 0
        || !cue.start_milliseconds.checked_add(cue.duration_milliseconds).is_some()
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
        Self { seat, preferences: CaptionPreferences::default(), cues: BTreeMap::new(), localize }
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
            active.push(ActiveCaption { cue: cue.clone(), localized_text, localized_speaker });
        }
        active.sort_by_key(|entry| entry.cue.start_milliseconds);
        Ok(active)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    fn cue(id: &str, start: i64, duration: i64, kind: CaptionKind) -> CaptionCue {
        CaptionCue {
            id: id.to_string(),
            kind,
            start_milliseconds: start,
            duration_milliseconds: duration,
            text: "hi".to_string(),
            speaker: Some("Ann".to_string()),
            arguments: Vec::new(),
        }
    }

    #[test]
    fn timeline() {
        let owner = create_identity_owner("test");
        let mut timeline = CaptionTimeline::new(owner.seat(0), Box::new(|text, _| text.to_string()));
        timeline.replace(vec![cue("b", 2000, 1000, CaptionKind::Subtitle), cue("a", 1000, 2000, CaptionKind::Caption)]).unwrap();
        assert_eq!(timeline.active_at(1500).unwrap().len(), 1);
        let active = timeline.active_at(2500).unwrap();
        assert_eq!(active.len(), 2);
        assert_eq!(active[0].cue.id, "a");
        timeline.preferences.subtitles = false;
        assert_eq!(timeline.active_at(2500).unwrap().len(), 1);
        assert!(timeline.active_at(999999).unwrap().is_empty());
        assert!(timeline.add(cue("x", -1, 1, CaptionKind::Subtitle)).is_err());
        assert!(timeline.remove("a"));
        assert!(!timeline.remove("a"));
        timeline.clear();
        assert!(timeline.active_at(1500).unwrap().is_empty());
    }
}
