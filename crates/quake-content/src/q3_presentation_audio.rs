// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 presentation audio kernels. Pure core of
//! `src/content/q3/presentation/audio.ts`: sound handles, failed-sound
//! caching caps, and volume/attenuation terms.

pub const FAILED_SOUND_CAP: i32 = 256;
pub const VOLUME_MAX: f64 = 127.0;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Whether a registration path is accepted (non-empty, not dynamic).
pub fn registrable_path(path: &str) -> bool {
    !path.is_empty() && !path.starts_with('*')
}

/// Sound handle for a registered sound: index + 1, 0 for missing.
pub fn sound_handle(index: Option<usize>) -> i32 {
    match index {
        Some(i) => (i + 1) as i32,
        None => 0,
    }
}

/// Whether a missing sound should still be cached (first 256 failures).
pub fn cache_missing(failed_so_far: i32) -> bool {
    failed_so_far < FAILED_SOUND_CAP
}

/// Raw volume to playback volume (/127).
pub fn playback_volume(volume: f64) -> f64 {
    volume / VOLUME_MAX
}

/// Attenuation: local sounds are unattenuated.
pub fn attenuation(is_local: bool) -> i32 {
    if is_local {
        0
    } else {
        1
    }
}

/// Loop lifetime: persistent for real loops, else per-frame.
pub fn loop_persistent(real_loop: bool) -> bool {
    real_loop
}

// --- Live layer: Q3PresentationSoundBank + Q3PresentationAudio ---
// Port of `Q3PresentationSoundBank` / `Q3PresentationAudio` in
// `src/content/q3/presentation/audio.ts`. The bank owns registration
// handles, failed-sound caching and the nil-sound guard; the audio
// target dispatches seat-scoped one-shot / loop playback.

use std::collections::HashMap;

/// Loader seam (`SoundBank.register` in TS).
pub trait SoundBankHost {
    /// Returns the bank index for `path`, or `None` when absent.
    fn load(&mut self, path: &str, compressed: bool) -> Option<usize>;
}

/// Sound origin in a playback request.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SoundOriginKind {
    Local,
    Fixed([f64; 3]),
    Actor(u32),
}

/// One-shot playback request published to the audio target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaySoundRequest {
    pub handle: i32,
    pub actor: Option<u32>,
    pub origin: SoundOriginKind,
    pub channel: i32,
    pub volume: f64,
    pub attenuation: i32,
}

/// Loop playback request.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoopSoundRequest {
    pub handle: i32,
    pub actor: u32,
    pub origin: [f64; 3],
    pub velocity: [f64; 3],
    pub volume: f64,
    pub attenuation: i32,
    pub frame: i32,
    pub persistent: bool,
}

/// Seat-scoped audio target (`Q3AudioTarget` in TS).
pub trait AudioSeatTarget {
    fn seat(&self) -> u32;
    fn actor(&self, source_number: i32) -> Option<u32>;
    fn frame_number(&self) -> i32;
    fn play(&mut self, request: PlaySoundRequest);
    fn loop_sound(&mut self, request: LoopSoundRequest);
    fn update_actor(&mut self, actor: u32, position: [f64; 3]);
    fn stop_loop(&mut self, seat: u32, actor: u32);
}

/// `Q3PresentationSoundBank` live state.
#[derive(Debug, Default)]
pub struct Q3PresentationSoundBank {
    requests: HashMap<String, i32>,
    failed: i32,
    operations: i32,
}

impl Q3PresentationSoundBank {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pending_operations(&self) -> i32 {
        self.operations
    }

    pub fn failed_count(&self) -> i32 {
        self.failed
    }

    pub fn handle_for(&self, path: &str) -> Option<i32> {
        self.requests.get(path).copied()
    }

    /// `registerSound` — `null` faults, non-registrable paths return
    /// `None`, prior registrations are cached, misses are cached up to
    /// 256 failures.
    pub fn register_sound<H: SoundBankHost>(
        &mut self,
        path: Option<&str>,
        compressed: bool,
        host: &mut H,
    ) -> Result<Option<i32>, String> {
        let path = match path {
            None => return Err("S_RegisterSound dereferences NULL name at strlen".to_string()),
            Some(p) => p,
        };
        if !registrable_path(path) {
            return Ok(None);
        }
        if let Some(handle) = self.requests.get(path) {
            return Ok(Some(*handle));
        }
        self.operations += 1;
        let loaded = host.load(path, compressed);
        self.operations -= 1;
        let handle = sound_handle(loaded);
        if loaded.is_none() {
            if cache_missing(self.failed) {
                self.requests.insert(path.to_string(), 0);
            }
            self.failed += 1;
            return Ok(None);
        }
        self.requests.insert(path.to_string(), handle);
        Ok(Some(handle))
    }

    /// Checkpoint requires no pending registration.
    pub fn checkpoint_guard(&self) -> Result<(), String> {
        if self.operations != 0 {
            return Err("Cannot checkpoint pending sound registration".to_string());
        }
        Ok(())
    }
}

/// `Q3PresentationAudio` live dispatcher.
pub struct Q3PresentationAudio<T: AudioSeatTarget> {
    pub target: T,
}

impl<T: AudioSeatTarget> Q3PresentationAudio<T> {
    pub fn new(target: T) -> Self {
        Self { target }
    }

    fn resolve_actor(&self, entity: i32) -> Option<u32> {
        if entity < 0 {
            None
        } else {
            self.target.actor(entity)
        }
    }

    fn play(&mut self, handle: i32, actor: Option<u32>, origin: SoundOriginKind, channel: i32, volume: f64) {
        let is_local = origin == SoundOriginKind::Local;
        self.target.play(PlaySoundRequest {
            handle,
            actor,
            origin,
            channel,
            volume,
            attenuation: attenuation(is_local),
        });
    }

    /// `startSourceSound` — origin-driven routing.
    pub fn start_source_sound(
        &mut self,
        handle: Option<i32>,
        entity: i32,
        channel: i32,
        volume: f64,
        origin: SoundOriginKind,
    ) -> Result<(), String> {
        let handle = match handle {
            Some(h) if h != 0 => h,
            _ => return Ok(()),
        };
        let actor = self.resolve_actor(entity);
        let origin = match origin {
            SoundOriginKind::Actor(source) if self.target.actor(source as i32).is_none() => {
                return Ok(());
            }
            other => other,
        };
        self.play(handle, actor, origin, channel, playback_volume(volume));
        Ok(())
    }

    /// `startSound` — fixed origin wins over the actor origin.
    pub fn start_sound(&mut self, handle: Option<i32>, entity: i32, channel: i32, origin: Option<[f64; 3]>) {
        let handle = match handle {
            Some(h) if h != 0 => h,
            _ => return,
        };
        let actor = self.resolve_actor(entity);
        let origin = match origin {
            Some(position) => SoundOriginKind::Fixed(position),
            None => match actor {
                Some(a) => SoundOriginKind::Actor(a),
                None => return,
            },
        };
        self.play(handle, actor, origin, channel, 1.0);
    }

    /// `startLocalSound` — unattenuated local playback.
    pub fn start_local_sound(&mut self, handle: Option<i32>, channel: i32) {
        let handle = match handle {
            Some(h) if h != 0 => h,
            _ => return,
        };
        self.target.play(PlaySoundRequest {
            handle,
            actor: None,
            origin: SoundOriginKind::Local,
            channel,
            volume: 1.0,
            attenuation: attenuation(true),
        });
    }

    /// `addLoopSound` — dropped when the actor has no mapping.
    pub fn add_loop_sound(
        &mut self,
        handle: Option<i32>,
        entity: i32,
        origin: [f64; 3],
        velocity: [f64; 3],
        real_loop: bool,
    ) {
        let handle = match handle {
            Some(h) if h != 0 => h,
            _ => return,
        };
        let actor = match self.target.actor(entity) {
            Some(a) => a,
            None => return,
        };
        let frame = self.target.frame_number();
        self.target.loop_sound(LoopSoundRequest {
            handle,
            actor,
            origin,
            velocity,
            volume: 1.0,
            attenuation: attenuation(false),
            frame,
            persistent: loop_persistent(real_loop),
        });
    }

    /// `updateSoundPosition`.
    pub fn update_sound_position(&mut self, entity: i32, origin: [f64; 3]) {
        if let Some(actor) = self.target.actor(entity) {
            self.target.update_actor(actor, origin);
        }
    }

    /// `stopLoopingSound` — seat-scoped stop.
    pub fn stop_looping_sound(&mut self, entity: i32) {
        if let Some(actor) = self.target.actor(entity) {
            let seat = self.target.seat();
            self.target.stop_loop(seat, actor);
        }
    }
}

#[cfg(test)]
mod q3_presentation_audio_tests {
    use super::*;

    #[test]
    fn sounds() {
        assert_eq!(FAILED_SOUND_CAP, 256);
        assert!(!registrable_path(""));
        assert!(!registrable_path("*dynamic"));
        assert!(registrable_path("sound/weapons/change.wav"));
        assert_eq!(sound_handle(None), 0);
        assert_eq!(sound_handle(Some(0)), 1);
        assert_eq!(sound_handle(Some(4)), 5);
        assert!(cache_missing(0));
        assert!(cache_missing(255));
        assert!(!cache_missing(256));
        assert_eq!(playback_volume(127.0), 1.0);
        assert_eq!(playback_volume(0.0), 0.0);
        assert_eq!(attenuation(true), 0);
        assert_eq!(attenuation(false), 1);
        assert!(loop_persistent(true));
        assert!(!loop_persistent(false));
    }
}
