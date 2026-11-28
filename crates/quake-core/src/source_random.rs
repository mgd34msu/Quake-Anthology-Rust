// SPDX-License-Identifier: GPL-2.0-or-later
//! glibc TYPE_3 random source.
//! Port of `src/app/bootstrap/simulation/random.ts` (`SourceRandom`,
//! classic profile): instance-owned glibc rand/srand.

/// Instance-owned glibc TYPE_3 rand/srand, adapted from the Q3 donor
/// native-random.ts.
#[derive(Clone, Debug)]
pub struct SourceRandom {
    words: [i32; 31],
    front: usize,
    rear: usize,
    draws: u64,
}

impl Default for SourceRandom {
    fn default() -> Self {
        Self::new(1)
    }
}

impl SourceRandom {
    /// Seed the classic stream. Seed must be a uint32.
    pub fn new(seed: u32) -> Self {
        let mut words = [0i32; 31];
        let mut word = if seed == 0 { 1 } else { seed } as i64;
        words[0] = word as i32;
        for slot in words.iter_mut().skip(1) {
            word = 16807 * (word % 127773) - 2836 * (word / 127773);
            if word < 0 {
                word += 2147483647;
            }
            *slot = word as i32;
        }
        let mut random = Self {
            words,
            front: 3,
            rear: 0,
            draws: 0,
        };
        for _ in 0..310 {
            random.draw();
        }
        random
    }

    /// Draw the next integer.
    pub fn next_integer(&mut self) -> i32 {
        self.draws += 1;
        self.draw()
    }

    /// Draw a unit float in [0, 1].
    pub fn next_unit(&mut self) -> f32 {
        let value = (self.next_integer() as i64 & 0x7fff) as f64 / 0x7fff as f64;
        (value as f32) as f64 as f32
    }

    /// Checkpoint the stream state.
    pub fn checkpoint(&self) -> ([i32; 31], usize, usize, u64) {
        (self.words, self.front, self.rear, self.draws)
    }

    /// Restore a checkpointed stream state.
    pub fn restore(&mut self, state: ([i32; 31], usize, usize, u64)) -> Result<(), String> {
        let (words, front, rear, draws) = state;
        if front >= 31 || rear >= 31 {
            return Err("Invalid source random state".to_string());
        }
        self.words = words;
        self.front = front;
        self.rear = rear;
        self.draws = draws;
        Ok(())
    }

    fn draw(&mut self) -> i32 {
        let first = self.words[self.front];
        let second = self.words[self.rear] as u32;
        let sum = first.wrapping_add(second as i32) as u32;
        self.words[self.front] = sum as i32;
        self.front = (self.front + 1) % 31;
        self.rear = (self.rear + 1) % 31;
        (sum >> 1) as i32
    }
}
