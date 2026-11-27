// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease MT19937 random (`core/random/q2-rerelease.ts`).
//! Distribution profile: Microsoft STL vs-2022-17.6 `<random>`.

use quake_contracts::numeric::RandomState;

const WORDS: usize = 624;
const DEFAULT_SEED: u32 = 5489;

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

pub struct Q2RereleaseRandom {
    words: [u32; WORDS],
    index: usize,
    draws: u64,
}

impl Default for Q2RereleaseRandom {
    fn default() -> Self {
        Self::with_seed(DEFAULT_SEED)
    }
}

impl Q2RereleaseRandom {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_seed(seed: u32) -> Self {
        let mut words = [0u32; WORDS];
        words[0] = seed;
        for i in 1..WORDS {
            let previous = words[i - 1];
            words[i] =
                (1812433253u32.wrapping_mul(previous ^ (previous >> 30))).wrapping_add(i as u32);
        }
        Self {
            words,
            index: WORDS,
            draws: 0,
        }
    }

    pub fn next_uint32(&mut self) -> u32 {
        if self.index == WORDS {
            for i in 0..WORDS {
                let joined =
                    (self.words[i] & 0x8000_0000) | (self.words[(i + 1) % WORDS] & 0x7fff_ffff);
                let twist = if joined & 1 == 0 { 0 } else { 0x9908_b0df };
                self.words[i] = self.words[(i + 397) % WORDS] ^ (joined >> 1) ^ twist;
            }
            self.index = 0;
        }
        let mut value = self.words[self.index];
        self.index += 1;
        value ^= value >> 11;
        value ^= (value << 7) & 0x9d2c_5680;
        value ^= (value << 15) & 0xefc6_0000;
        value ^= value >> 18;
        self.draws += 1;
        value
    }

    pub fn float(&mut self) -> f64 {
        self.float_range(0.0, 1.0)
    }

    pub fn float_max(&mut self, max_exclusive: f64) -> f64 {
        self.float_range(0.0, max_exclusive)
    }

    pub fn float_range(&mut self, min_inclusive: f64, max_exclusive: f64) -> f64 {
        let minimum = fround(min_inclusive);
        let maximum = fround(max_exclusive);
        if !minimum.is_finite() || !maximum.is_finite() || minimum > maximum {
            panic!("Invalid rerelease float range");
        }
        let unit = fround(fround(self.next_uint32() as f64) / 4294967296.0);
        fround(fround(unit * fround(maximum - minimum)) + minimum)
    }

    pub fn integer(&mut self) -> u32 {
        self.next_uint32()
    }

    pub fn integer_max(&mut self, max_exclusive: i64) -> i64 {
        if max_exclusive <= 0 {
            return 0;
        }
        self.integer_range(0, max_exclusive)
    }

    pub fn integer_range(&mut self, minimum: i64, maximum: i64) -> i64 {
        if minimum < -0x8000_0000 || maximum > 0x7fff_ffff {
            panic!("Invalid rerelease int32 range");
        }
        if minimum >= maximum {
            panic!("Empty rerelease int32 range");
        }
        if minimum == maximum - 1 {
            return minimum;
        }
        minimum + self.offset((maximum - minimum) as u64) as i64
    }

    pub fn integer64(&mut self, minimum: i64, maximum: i64) -> i64 {
        if minimum > maximum {
            panic!("Invalid rerelease int64 range");
        }
        let range = (maximum as i128 - minimum as i128 + 1) as u64;
        minimum.wrapping_add(self.offset(range) as i64)
    }

    pub fn time_milliseconds(&mut self, minimum: i64, maximum: i64) -> i64 {
        if minimum > maximum {
            panic!("Invalid rerelease int64 range");
        }
        self.integer64(minimum, maximum)
    }

    fn offset(&mut self, range: u64) -> u64 {
        let bits: u32 = if range > 1 << 32 { 64 } else { 32 };
        let modulus: u128 = 1u128 << bits;
        let mask = modulus - 1;
        let range128 = range as u128;
        let threshold = (modulus - range128) % range128;
        loop {
            let mut sample = self.next_uint32() as u128;
            if bits == 64 {
                sample = (sample << 32) | self.next_uint32() as u128;
            }
            let product = sample * range128;
            if (product & mask) >= threshold {
                return (product >> bits) as u64;
            }
        }
    }

    pub fn checkpoint(&self) -> RandomState {
        RandomState::Q2RereleaseMt19937 {
            words: self.words.to_vec(),
            index: self.index,
            draws: self.draws,
        }
    }

    pub fn capture(&self) -> RandomState {
        self.checkpoint()
    }

    pub fn restore(&mut self, state: &RandomState) {
        let RandomState::Q2RereleaseMt19937 {
            words,
            index,
            draws,
        } = state
        else {
            panic!("Invalid rerelease MT19937 checkpoint");
        };
        if words.len() != WORDS || *index > WORDS {
            panic!("Invalid rerelease MT19937 checkpoint");
        }
        self.words.copy_from_slice(words);
        self.index = *index;
        self.draws = *draws;
    }
}
