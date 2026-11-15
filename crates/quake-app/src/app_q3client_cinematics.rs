// NEEDS-LIB-REGISTRATION: pub mod app_q3client_cinematics; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client cinematics live layer.
//! Port of `src/app/bootstrap/q3-client/cinematics.ts`
//! (`ApplicationQ3Cinematics`): 16-slot allocation, `playMode`/
//! `playGuest` bit mapping, `runGuest`/`stopGuest` status codes, and
//! checkpoint version/slot validation. Decoders, image allocation,
//! and the PCM mixer stay host-bound; this module owns slot
//! occupancy, path/extension gating, and checkpoint facts over the
//! existing `scores` cinematic record layouts.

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

    /// Checkpoint slot validation: indices < 16, unique, sources present.
    pub fn validate_checkpoint(
        movies: &[(usize, &str)],
        sources: &HashSet<String>,
    ) -> Result<(), String> {
        let mut slots = HashSet::new();
        for (index, path) in movies {
            if *index >= MAX_CINEMATIC_SLOTS || !slots.insert(*index) || !sources.contains(*path) {
                return Err("invalid cinematic slot or source".to_string());
            }
        }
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
