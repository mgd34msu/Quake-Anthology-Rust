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

/// `SoundRegistration` in `src/content/q3/presentation/audio.ts`: the
/// compressed intent of one `path` entry and its loaded sound handle,
/// or `None` when the sound is missing.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundRegistration {
    pub path: String,
    pub compressed: bool,
    pub sound: Option<i32>,
}

/// Checkpoint plan (`captureCheckpoint` in `audio.ts`): one row per
/// registration. `resource` is the `SoundAsset.resource` binding (TS
/// `ResourceId`); the host seam (`SoundBankHost::load`) carries only
/// the bank index, so the resource side is always `None` here.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundCheckpointEntry {
    pub path: String,
    pub compressed: bool,
    pub handle: i32,
    pub resource: Option<String>,
}

/// `Q3AudioTarget` in TS: seat-scoped audio target. `seat`/`sounds`
/// are the TS readonly fields (exposed here as accessor methods).
pub trait Q3AudioTarget {
    fn seat(&self) -> u32;
    fn sounds(&self) -> &Q3PresentationSoundBank;
    fn actor(&self, source_number: i32) -> Option<u32>;
    fn frame_number(&self) -> i32;
    fn play(&mut self, request: PlaySoundRequest);
    fn loop_sound(&mut self, request: LoopSoundRequest);
    fn update_actor(&mut self, actor: u32, position: [f64; 3]);
    fn stop_loop(&mut self, seat: u32, actor: u32);
}

/// Legacy seat-target name kept for existing callers.
pub trait AudioSeatTarget: Q3AudioTarget {}

/// `Q3PresentationSoundBank` live state.
#[derive(Debug, Default)]
pub struct Q3PresentationSoundBank {
    requests: HashMap<String, SoundRegistration>,
    /// Unique loaded handles in first-seen order (`registered` in TS).
    registered: Vec<i32>,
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
        self.requests.get(path).map(|row| row.sound.unwrap_or(0))
    }

    /// `registrations` — snapshot of every cached registration.
    pub fn registrations(&self) -> Vec<SoundRegistration> {
        self.requests.values().cloned().collect()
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
        if let Some(row) = self.requests.get(path) {
            return Ok(row.sound);
        }
        self.operations += 1;
        let loaded = host.load(path, compressed);
        self.operations -= 1;
        let handle = sound_handle(loaded);
        if loaded.is_none() {
            if cache_missing(self.failed) {
                self.requests.insert(
                    path.to_string(),
                    SoundRegistration {
                        path: path.to_string(),
                        compressed,
                        sound: None,
                    },
                );
            }
            self.failed += 1;
            return Ok(None);
        }
        if !self.registered.contains(&handle) {
            self.registered.push(handle);
        }
        self.requests.insert(
            path.to_string(),
            SoundRegistration {
                path: path.to_string(),
                compressed,
                sound: Some(handle),
            },
        );
        Ok(Some(handle))
    }

    /// `sound` — synchronous registration (`loadSync` in TS). `None`
    /// returns `None` (no fault), non-registrable paths are still
    /// loaded, misses are always cached (no failed cap, no pending
    /// operation on either side).
    pub fn sound<H: SoundBankHost>(
        &mut self,
        path: Option<&str>,
        compressed: bool,
        host: &mut H,
    ) -> Option<i32> {
        let path = path?;
        if let Some(row) = self.requests.get(path) {
            return row.sound;
        }
        let loaded = host.load(path, compressed);
        let handle = sound_handle(loaded);
        if loaded.is_some() && !self.registered.contains(&handle) {
            self.registered.push(handle);
        }
        let sound = loaded.map(|_| handle);
        self.requests.insert(
            path.to_string(),
            SoundRegistration {
                path: path.to_string(),
                compressed,
                sound,
            },
        );
        sound
    }

    /// `indexForSound` — handle for a loaded sound, 0 for missing.
    /// Unknown loaded sounds fault.
    pub fn index_for_sound(&self, sound: Option<i32>) -> Result<i32, String> {
        match sound {
            None => Ok(0),
            Some(0) => Ok(0),
            Some(handle) => {
                if self.registered.contains(&handle) {
                    Ok(handle)
                } else {
                    Err("PCM does not belong to this cgame sound bank".to_string())
                }
            }
        }
    }

    /// `asset` — resolves a loaded sound to its handle (`zeroSound`
    /// is handle 0, carried as `None`).
    pub fn asset(&self, sound: Option<i32>) -> Result<Option<i32>, String> {
        let index = self.index_for_sound(sound)?;
        if index == 0 {
            Ok(None)
        } else {
            Ok(Some(index))
        }
    }

    /// `soundAtIndex` — loaded sound for a handle, `None` for 0.
    /// Unknown handles fault.
    pub fn sound_at_index(&self, index: i32) -> Result<Option<i32>, String> {
        if index == 0 {
            return Ok(None);
        }
        if self.registered.contains(&index) {
            Ok(Some(index))
        } else {
            Err(format!("Q3 sound handle {index} is not registered"))
        }
    }

    /// `soundForIndex` — loaded sound for a handle, `None` for 0 and
    /// for unknown handles (no fault).
    pub fn sound_for_index(&self, index: i32) -> Option<i32> {
        if index == 0 {
            return None;
        }
        if self.registered.contains(&index) {
            Some(index)
        } else {
            None
        }
    }

    /// Checkpoint requires no pending registration.
    pub fn checkpoint_guard(&self) -> Result<(), String> {
        if self.operations != 0 {
            return Err("Cannot checkpoint pending sound registration".to_string());
        }
        Ok(())
    }

    /// Restore requires an empty owner (`restoreCheckpoint` gate).
    pub fn restore_guard(&self) -> Result<(), String> {
        if self.operations != 0 || !self.requests.is_empty() {
            return Err("Sound restore requires an empty owner".to_string());
        }
        Ok(())
    }

    /// `captureCheckpoint` — one row per cached registration, sorted
    /// by handle for determinism (TS iterates the request map in
    /// insertion order).
    pub fn capture_checkpoint(&self) -> Result<Vec<SoundCheckpointEntry>, String> {
        self.checkpoint_guard()?;
        let mut rows: Vec<SoundCheckpointEntry> = self
            .requests
            .values()
            .map(|row| SoundCheckpointEntry {
                path: row.path.clone(),
                compressed: row.compressed,
                handle: row.sound.unwrap_or(0),
                resource: None,
            })
            .collect();
        rows.sort_by(|a, b| a.handle.cmp(&b.handle).then_with(|| a.path.cmp(&b.path)));
        Ok(rows)
    }

    /// `restoreCheckpoint` — re-registration and binding
    /// verification against decoded checkpoint rows.
    pub fn restore_checkpoint<H: SoundBankHost>(
        &mut self,
        host: &mut H,
        saved: &[SoundCheckpointEntry],
    ) -> Result<(), String> {
        self.restore_guard()?;
        for row in saved {
            let sound = self.register_sound(Some(row.path.as_str()), row.compressed, host)?;
            let handle = self.index_for_sound(sound)?;
            // The host seam carries no resource id, so the new
            // resource is always `None` (`SoundCheckpointEntry::resource`
            // docs); a saved `Some` therefore mismatches.
            if handle != row.handle || row.resource.is_some() {
                return Err("sound resource binding changed".to_string());
            }
        }
        Ok(())
    }
}

/// `Q3PresentationAudio` live dispatcher.
pub struct Q3PresentationAudio<T: Q3AudioTarget> {
    pub target: T,
}

impl<T: Q3AudioTarget> Q3PresentationAudio<T> {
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

    fn play(
        &mut self,
        handle: i32,
        actor: Option<u32>,
        origin: SoundOriginKind,
        channel: i32,
        volume: f64,
    ) {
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

    /// `startSourceSound` — origin-driven routing. The input
    /// `Actor(source)` carries a source number (`VoiceOrigin.entity`)
    /// and is resolved to the playback actor id before publish.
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
            SoundOriginKind::Actor(source) => match self.target.actor(source as i32) {
                Some(origin_actor) => SoundOriginKind::Actor(origin_actor),
                None => return Ok(()),
            },
            other => other,
        };
        self.play(handle, actor, origin, channel, playback_volume(volume));
        Ok(())
    }

    /// `startSound` — fixed origin wins over the actor origin.
    pub fn start_sound(
        &mut self,
        handle: Option<i32>,
        entity: i32,
        channel: i32,
        origin: Option<[f64; 3]>,
    ) {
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
