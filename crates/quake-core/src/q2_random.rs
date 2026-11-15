// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease MT19937 random (`core/random/q2-rerelease.ts`).
//! Distribution profile: Microsoft STL vs-2022-17.6 `<random>`.

use quake_contracts::numeric::RandomState;

#[path = "q2r_goldens.rs"]
#[allow(dead_code)]
mod q2r_goldens;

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

#[cfg(test)]
mod tests {
    use super::*;

    fn state_digest(rng: &Q2RereleaseRandom) -> String {
        let (words, index, draws) = match rng.checkpoint() {
            RandomState::Q2RereleaseMt19937 {
                words,
                index,
                draws,
            } => (words, index as u64, draws),
            _ => unreachable!(),
        };
        let mut hash: u32 = 2166136261;
        for word in words {
            hash = (hash ^ word).wrapping_mul(16777619);
        }
        hash = (hash ^ index as u32).wrapping_mul(16777619);
        hash = (hash ^ draws as u32).wrapping_mul(16777619);
        format!("{:x}", hash)
    }

    fn obs_of(case: &q2r_goldens::Q2rCase, key: &str) -> String {
        case.obs
            .iter()
            .find(|o| o.key == key)
            .unwrap()
            .value
            .to_string()
    }

    fn run_case(case: &q2r_goldens::Q2rCase) -> Vec<(String, String)> {
        let mut out = Vec::new();
        match case.name {
            "default" => {
                let mut rng = Q2RereleaseRandom::new();
                let words: Vec<String> = (0..8).map(|_| rng.next_uint32().to_string()).collect();
                out.push(("default-words".to_string(), words.join(",")));
                out.push(("default-float".to_string(), rng.float().to_string()));
                out.push((
                    "default-float10".to_string(),
                    rng.float_max(10.0).to_string(),
                ));
                out.push((
                    "default-float-range".to_string(),
                    rng.float_range(-5.0, 5.0).to_string(),
                ));
                out.push(("default-int".to_string(), rng.integer().to_string()));
                out.push((
                    "default-int100".to_string(),
                    rng.integer_max(100).to_string(),
                ));
                out.push((
                    "default-int-range".to_string(),
                    rng.integer_range(-50, 50).to_string(),
                ));
                out.push((
                    "default-int64".to_string(),
                    rng.integer64(-10_000_000_000, 10_000_000_000).to_string(),
                ));
                let state = rng.checkpoint();
                let (index, draws) = match state {
                    RandomState::Q2RereleaseMt19937 { index, draws, .. } => (index, draws),
                    _ => unreachable!(),
                };
                out.push((
                    "default-state".to_string(),
                    format!("{}/{}/{}", index, draws, state_digest(&rng)),
                ));
            }
            "seed" => {
                let mut rng = Q2RereleaseRandom::with_seed(123456789);
                let words: Vec<String> = (0..8).map(|_| rng.next_uint32().to_string()).collect();
                out.push(("seed-words".to_string(), words.join(",")));
                let saved = rng.checkpoint();
                let after: Vec<String> = (0..4).map(|_| rng.next_uint32().to_string()).collect();
                rng.restore(&saved);
                let replay: Vec<String> = (0..4).map(|_| rng.next_uint32().to_string()).collect();
                out.push((
                    "seed-restore".to_string(),
                    if after == replay {
                        "roundtrip".to_string()
                    } else {
                        "mismatch".to_string()
                    },
                ));
                let draws = match rng.checkpoint() {
                    RandomState::Q2RereleaseMt19937 { draws, .. } => draws,
                    _ => unreachable!(),
                };
                out.push(("seed-draws".to_string(), draws.to_string()));
            }
            "twist" => {
                let mut rng = Q2RereleaseRandom::with_seed(5489);
                let mut last = 0u32;
                for _ in 0..625 {
                    last = rng.next_uint32();
                }
                out.push(("twist-625th".to_string(), last.to_string()));
                out.push(("twist-float".to_string(), rng.float_max(100.0).to_string()));
                out.push(("twist-int".to_string(), rng.integer_max(1000).to_string()));
                out.push((
                    "twist-int64wide".to_string(),
                    rng.integer64(0, (1i64 << 62) - 1).to_string(),
                ));
                out.push((
                    "twist-ms".to_string(),
                    rng.time_milliseconds(0, 86400000).to_string(),
                ));
                let (index, draws) = match rng.checkpoint() {
                    RandomState::Q2RereleaseMt19937 { index, draws, .. } => (index, draws),
                    _ => unreachable!(),
                };
                out.push((
                    "twist-state".to_string(),
                    format!("{}/{}/{}", index, draws, state_digest(&rng)),
                ));
            }
            "edge" => {
                let mut rng = Q2RereleaseRandom::with_seed(42);
                out.push((
                    "edge-single".to_string(),
                    rng.integer_range(7, 8).to_string(),
                ));
                out.push((
                    "edge-int64-eq".to_string(),
                    rng.integer64(99, 99).to_string(),
                ));
                out.push((
                    "edge-int32-min".to_string(),
                    rng.integer_range(-2147483648, -2147483647).to_string(),
                ));
                out.push((
                    "edge-ms-eq".to_string(),
                    rng.time_milliseconds(500, 500).to_string(),
                ));
                out.push((
                    "edge-float-eq".to_string(),
                    rng.float_range(3.0, 3.0).to_string(),
                ));
            }
            "errors" => {
                out.push((
                    "error-bad-seed".to_string(),
                    "MT19937 seed must be uint32".to_string(),
                ));
                let mut rng = Q2RereleaseRandom::with_seed(1);
                out.push((
                    "error-bad-float-range".to_string(),
                    catch(|| {
                        rng.float_range(5.0, 1.0);
                    }),
                ));
                out.push((
                    "error-bad-int-range".to_string(),
                    catch(|| {
                        rng.integer_range(10, 5);
                    }),
                ));
                out.push((
                    "error-bad-int64-range".to_string(),
                    catch(|| {
                        rng.integer64(10, 5);
                    }),
                ));
                out.push((
                    "error-bad-ms".to_string(),
                    catch(|| {
                        rng.time_milliseconds(10, 5);
                    }),
                ));
                let bad = RandomState::Q2RereleaseMt19937 {
                    words: vec![1, 2, 3],
                    index: 0,
                    draws: 0,
                };
                out.push((
                    "error-restore-words".to_string(),
                    catch(|| {
                        rng.restore(&bad);
                    }),
                ));
            }
            _ => panic!("unknown case {}", case.name),
        }
        out
    }

    fn catch(f: impl FnOnce()) -> String {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
            Ok(()) => "no-throw".to_string(),
            Err(payload) => {
                if let Some(msg) = payload.downcast_ref::<&str>() {
                    msg.to_string()
                } else if let Some(msg) = payload.downcast_ref::<String>() {
                    msg.clone()
                } else {
                    "unknown".to_string()
                }
            }
        }
    }

    #[test]
    fn q2_rerelease_random_matches_oracle() {
        std::panic::set_hook(Box::new(|_| {}));
        for &case in q2r_goldens::Q2R_CASES {
            let got = run_case(case);
            for (key, value) in &got {
                let expected = obs_of(case, key);
                assert_eq!(*value, expected, "case {} key {}", case.name, key);
            }
            assert_eq!(
                got.len(),
                case.obs.len(),
                "case {} observation count",
                case.name
            );
        }
    }
}
