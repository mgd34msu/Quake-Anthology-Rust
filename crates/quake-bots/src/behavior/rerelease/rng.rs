// SPDX-License-Identifier: GPL-2.0-or-later
//! Seeded RNG. Port of `bots/behavior/rerelease/rng.ts`.

pub const WARMUP_DRAWS: usize = 8;

/// Mirrors the TS `BotRandomT` interface: a float in [0, 1).
pub trait BotRandomT {
    fn next(&mut self) -> f64;
}

impl BotRandomT for Xorshift32 {
    fn next(&mut self) -> f64 {
        self.next_f64()
    }
}

pub struct Xorshift32 {
    state: i64,
}

impl Xorshift32 {
    pub fn new(seed: i32) -> Self {
        let mut rng = Xorshift32 {
            state: if seed == 0 { 0x1a2b3c4d } else { seed as i64 },
        };
        for _ in 0..WARMUP_DRAWS {
            rng.next_f64();
        }
        rng
    }
    pub fn next_f64(&mut self) -> f64 {
        let mut x = self.state as i32;
        x ^= x << 13;
        x ^= ((x as u32) >> 17) as i32;
        x ^= x << 5;
        self.state = x as i64;
        (x as u32) as f64 / 4294967296.0
    }
    pub fn peek(&self) -> i32 {
        self.state as i32
    }
    pub fn restore(&mut self, state: i32) -> Result<(), String> {
        if state == 0 {
            return Err("Bot random checkpoint must be a nonzero signed 32-bit word".to_string());
        }
        self.state = state as i64;
        Ok(())
    }
    pub fn random_range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + self.next_f64() * (hi - lo)
    }
    pub fn random_index(&mut self, count: i64) -> i64 {
        if count <= 0 {
            return 0;
        }
        let i = (self.next_f64() * count as f64).floor();
        if i >= count as f64 {
            count - 1
        } else {
            i as i64
        }
    }
    pub fn random_chance(&mut self, percent: f64) -> bool {
        if percent <= 0.0 {
            return false;
        }
        if percent >= 100.0 {
            return true;
        }
        self.next_f64() * 100.0 < percent
    }
}
