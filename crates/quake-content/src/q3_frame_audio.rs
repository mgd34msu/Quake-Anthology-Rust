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
        if sound.is_none() {
            return None;
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffering() {
        let mut audio = ClientFrameAudio::new();
        audio.time = 1000;
        audio.add_buffered_sound(Some("a.wav".to_string()));
        audio.add_buffered_sound(None);
        assert_eq!(audio.play_buffered_sound(), Some("a.wav".to_string()));
        assert_eq!(audio.sound_time, 1750);
        assert_eq!(audio.play_buffered_sound(), None);
        audio.time = 100_000;
        let powerups: [i64; 16] = {
            let mut powerups = [0; 16];
            powerups[3] = 100_400;
            powerups
        };
        audio.old_time = 99_000;
        assert!(audio.powerup_timer_slots(&powerups).contains(&3));
        let mut far = [0; 16];
        far[3] = 106_000;
        assert!(audio.powerup_timer_slots(&far).is_empty());
        // Ring overflow advances the reader.
        let mut ring = ClientFrameAudio::new();
        for _ in 0..20 {
            ring.add_buffered_sound(Some("x.wav".to_string()));
        }
        assert_eq!(ring.sound_buffer_out, 1);
    }
}
