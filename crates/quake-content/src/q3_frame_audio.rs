// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 frame audio buffer.
//! Port of `src/content/q3/presentation/frame-audio.ts`
//! (`ClientFrameAudio`).

/// Buffered sounds per frame.
pub const SOUND_BUFFER_SIZE: usize = 20;

/// `ClientFrameAudio` in `src/content/q3/presentation/frame-audio.ts`.
#[derive(Clone, Debug, Default)]
pub struct ClientFrameAudio {
    pub sounds: Vec<Option<String>>,
    pub sound_buffer_in: usize,
    pub sound_buffer_out: usize,
    pub sound_time: i64,
    pub time: i64,
    pub old_time: i64,
}

impl ClientFrameAudio {
    pub fn new() -> Self {
        Self {
            sounds: vec![None; SOUND_BUFFER_SIZE],
            ..Default::default()
        }
    }

    /// `addBufferedSound`.
    pub fn add_buffered_sound(&mut self, sound: Option<String>) {
        let Some(sound) = sound else {
            return;
        };
        self.sounds[self.sound_buffer_in] = Some(sound);
        self.sound_buffer_in = (self.sound_buffer_in + 1) % SOUND_BUFFER_SIZE;
        if self.sound_buffer_in == self.sound_buffer_out {
            self.sound_buffer_out = (self.sound_buffer_out + 1) % SOUND_BUFFER_SIZE;
        }
    }

    /// `playBufferedSounds`: returns the sound to play.
    pub fn play_buffered_sound(&mut self) -> Option<String> {
        if self.sound_time >= self.time || self.sound_buffer_out == self.sound_buffer_in {
            return None;
        }
        let sound = self.sounds[self.sound_buffer_out].clone();
        sound.as_ref()?;
        self.sounds[self.sound_buffer_out] = None;
        self.sound_buffer_out = (self.sound_buffer_out + 1) % SOUND_BUFFER_SIZE;
        self.sound_time = self.time + 750;
        sound
    }

    /// `powerupTimerSounds`: slots whose expiry crossed a second.
    pub fn powerup_timer_slots(&self, powerups: &[i64; 16]) -> Vec<usize> {
        let mut crossed = Vec::new();
        for (slot, expiry) in powerups.iter().enumerate() {
            if *expiry <= self.time {
                continue;
            }
            let remaining = expiry - self.time;
            if remaining >= 5000 {
                continue;
            }
            let previous = expiry - self.old_time;
            if remaining / 1000 != previous / 1000 {
                crossed.push(slot);
            }
        }
        crossed
    }
}

// --- Live layer: ClientFrameAudioHost dispatch ---
// Port of `ClientFrameAudioHost` and the `playBufferedSounds` /
// `powerupTimerSounds` dispatch in
// `src/content/q3/presentation/frame-audio.ts` over the pure kernels
// above. Audio output stays host-bound through the trait seam; the
// buffer/time mutations reuse the kernels, never reimplemented here.

use quake_contracts::math::Vec3;

use crate::q3_presentation_runtime::RetailSnapshot;

/// `ClientFrameAudioHost` in `frame-audio.ts`: local + positioned sound
/// dispatch (`startLocalSound` / `startSound`). `PcmSound` is carried as
/// an `Option<String>` asset path, as elsewhere in the crate.
pub trait ClientFrameAudioHost {
    fn start_local_sound(&mut self, sound: Option<String>, channel: i32);
    fn start_sound(
        &mut self,
        origin: Option<Vec3>,
        entity: i32,
        channel: i32,
        sound: Option<String>,
    );
}

/// `media` in `frame-audio.ts`: the wear-off powerup sound.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameAudioMedia {
    pub wear_off_sound: Option<String>,
}

impl ClientFrameAudio {
    /// `ClientFrameAudio.playBufferedSounds` dispatch (`frame-audio.ts`):
    /// play the head of the ring on channel 7 through the host. Returns
    /// early when the 750 ms spacing holds or the ring is empty; a null
    /// head plays nothing, matching TS. Host remainder (never faked
    /// here): the `ClientGameState` sound buffer itself is owned by
    /// this struct; nothing else.
    pub fn play_buffered_sounds<H: ClientFrameAudioHost>(
        &mut self,
        host: &mut H,
    ) -> Result<(), String> {
        if self.sound_time >= self.time || self.sound_buffer_out == self.sound_buffer_in {
            return Ok(());
        }
        if self.sound_buffer_out >= SOUND_BUFFER_SIZE {
            return Err(format!(
                "CG_PlayBufferedSounds: sound buffer index {} outside 0..19",
                self.sound_buffer_out
            ));
        }
        let Some(sound) = self.play_buffered_sound() else {
            return Ok(());
        };
        host.start_local_sound(Some(sound), 7);
        Ok(())
    }

    /// `ClientFrameAudio.powerupTimerSounds` dispatch (`frame-audio.ts`):
    /// one wear-off sound per second-crossed powerup slot on channel 4,
    /// entity `client_num`. `powerups` carries the snapshot
    /// `playerState.powerups` expiries; `None` mirrors the TS
    /// null-snapshot throw. For the snapshot-direct form see
    /// [`Self::powerup_timer_sounds_snapshot`]. Host remainder (never
    /// faked here): `wear_off_sound` media loading.
    pub fn powerup_timer_sounds<H: ClientFrameAudioHost>(
        &self,
        host: &mut H,
        media: &FrameAudioMedia,
        client_num: i32,
        powerups: Option<&[i64; 16]>,
    ) -> Result<(), String> {
        let Some(powerups) = powerups else {
            return Err("CG_PowerupTimerSounds requires an active snapshot".to_string());
        };
        for _slot in self.powerup_timer_slots(powerups) {
            host.start_sound(None, client_num, 4, media.wear_off_sound.clone());
        }
        Ok(())
    }

    /// Snapshot leg of `ClientFrameAudio.powerupTimerSounds`
    /// (`frame-audio.ts:42` reads `snap.playerState.powerups`): reads
    /// the 16 `RetailSnapshot.powerups` expiries and `client_num`
    /// directly and dispatches one wear-off sound per second-crossed
    /// slot on channel 4. `None` mirrors the TS null-snapshot throw.
    /// `RetailSnapshot.powerups` is `[i32; 16]`; expiries widen to
    /// `i64` for the existing [`Self::powerup_timer_slots`] kernel,
    /// which owns the expiry/remaining/5000 ms/second-cross logic.
    /// Frame time comes from this struct's `time` / `old_time`,
    /// matching `state.time` / `state.oldTime` in TS.
    pub fn powerup_timer_sounds_snapshot<H: ClientFrameAudioHost>(
        &self,
        host: &mut H,
        media: &FrameAudioMedia,
        snapshot: Option<&RetailSnapshot>,
    ) -> Result<(), String> {
        let Some(snapshot) = snapshot else {
            return Err("CG_PowerupTimerSounds requires an active snapshot".to_string());
        };
        let mut expiries = [0i64; 16];
        for (slot, expiry) in snapshot.powerups.iter().enumerate() {
            expiries[slot] = *expiry as i64;
        }
        self.powerup_timer_sounds(host, media, snapshot.client_num, Some(&expiries))
    }
}
