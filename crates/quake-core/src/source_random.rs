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
        for index in 1..31 {
            word = 16807 * (word % 127773) - 2836 * (word / 127773);
            if word < 0 {
                word += 2147483647;
            }
            words[index] = word as i32;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seed_one_sequence() {
        // glibc rand() with srand(1): 1804289383, 846930886, ...
        let mut random = SourceRandom::new(1);
        assert_eq!(random.next_integer(), 1804289383);
        assert_eq!(random.next_integer(), 846930886);
        assert_eq!(random.next_integer(), 1681692777);
    }

    #[test]
    fn seed_zero_uses_one() {
        let mut zero = SourceRandom::new(0);
        let mut one = SourceRandom::new(1);
        assert_eq!(zero.next_integer(), one.next_integer());
    }

    #[test]
    fn unit_in_range() {
        let mut random = SourceRandom::new(42);
        for _ in 0..16 {
            let value = random.next_unit();
            assert!((0.0..=1.0).contains(&value));
        }
    }

    #[test]
    fn checkpoint_round_trip() {
        let mut random = SourceRandom::new(7);
        random.next_integer();
        let state = random.checkpoint();
        let expected = random.next_integer();
        random.restore(state).unwrap();
        assert_eq!(random.next_integer(), expected);
        assert_eq!(random.checkpoint().3, state.3 + 1);
    }

    #[test]
    fn rejects_bad_cursor() {
        let mut random = SourceRandom::new(1);
        let mut state = random.checkpoint();
        state.1 = 31;
        assert!(random.restore(state).is_err());
    }
}
