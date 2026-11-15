// SPDX-License-Identifier: GPL-2.0-or-later
//! bg_lib number parsing and game random.
//! Port of `src/core/game-numeric.ts`.

use quake_contracts::math::{vec3, Vec3};

use crate::numeric::q_rand;

#[path = "gamenum_goldens.rs"]
mod gamenum_goldens;

/// Result of [`scan_game_float`]: the scanned value and the offset past it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GameFloatScan {
    pub value: f64,
    pub next_offset: usize,
}

/// Source cursor over byte characters: a byte string owns its terminating
/// NUL, but no adjacent VM memory.
struct NumberInput {
    codes: Vec<u32>,
    offset: usize,
}

impl NumberInput {
    fn new(text: &str, offset: usize) -> Self {
        if offset > text.chars().count() {
            panic!("Game number cursor is outside its backing string");
        }
        let codes: Vec<u32> = text.chars().map(|c| c as u32).collect();
        for code in &codes {
            if *code > 255 {
                panic!("Game numbers require byte characters");
            }
        }
        Self { codes, offset }
    }

    fn byte(&self) -> i32 {
        if self.offset >= self.codes.len() {
            return 0;
        }
        let byte = self.codes[self.offset] as i32;
        if byte < 128 {
            byte
        } else {
            byte - 256
        }
    }

    fn take(&mut self) -> i32 {
        let byte = self.byte();
        self.offset += 1;
        byte
    }

    fn skip_whitespace(&mut self) {
        while self.byte() <= 32 && self.byte() != 0 {
            self.offset += 1;
        }
    }

    fn sign(&mut self) -> i32 {
        let byte = self.byte();
        if byte != 43 && byte != 45 {
            return 1;
        }
        self.offset += 1;
        if byte == 45 {
            -1
        } else {
            1
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FloatMode {
    Scalar,
    Scan,
}

fn read_float(input: &mut NumberInput, mode: FloatMode) -> f64 {
    input.skip_whitespace();
    if input.byte() == 0 {
        return 0.0;
    }
    let sign = input.sign();
    let mut value: f32 = 0.0;
    let mut character = if mode == FloatMode::Scalar {
        input.byte()
    } else {
        48
    };
    if input.byte() != 46 {
        loop {
            character = input.take();
            if !(48..=57).contains(&character) {
                break;
            }
            value = (value * 10.0) + (character as f32 - 48.0);
        }
    } else if mode == FloatMode::Scalar {
        input.offset += 1;
    }
    if character == 46 {
        let mut fraction = 0.1f32;
        loop {
            character = input.take();
            if !(48..=57).contains(&character) {
                break;
            }
            value = value + (character as f32 - 48.0) * fraction;
            fraction = fraction * 0.1f32;
        }
    }
    (value * sign as f32) as f64
}

/// bg_lib atof: decimal prefix only.
pub fn game_atof(text: &str) -> f64 {
    read_float(&mut NumberInput::new(text, 0), FloatMode::Scalar)
}

/// bg_lib atoi: wraps every integer digit operation.
pub fn game_atoi(text: &str) -> i32 {
    let mut input = NumberInput::new(text, 0);
    input.skip_whitespace();
    if input.byte() == 0 {
        return 0;
    }
    let sign = input.sign();
    let mut value: i32 = 0;
    loop {
        let character = input.take();
        if !(48..=57).contains(&character) {
            break;
        }
        value = value.wrapping_mul(10).wrapping_add(character - 48);
    }
    value.wrapping_mul(sign)
}

/// bg_lib _atof: consumes the first delimiter, even NUL, and leaves a
/// leading dot. Reads past the string see NUL.
pub fn scan_game_float(text: &str, offset: usize) -> GameFloatScan {
    let clamped = offset.min(text.chars().count());
    let mut input = NumberInput::new(text, clamped);
    let value = read_float(&mut input, FloatMode::Scan);
    GameFloatScan {
        value,
        next_offset: input.offset,
    }
}

/// QVM sscanf("%f %f %f"): components missing from a short string are zero.
pub fn scan_game_vector(text: &str) -> Vec3 {
    let mut input = NumberInput::new(text, 0);
    let x = read_float(&mut input, FloatMode::Scan) as f32;
    let y = read_float(&mut input, FloatMode::Scan) as f32;
    let z = read_float(&mut input, FloatMode::Scan) as f32;
    vec3(x, y, z)
}

/// Instance-owned bg_lib rand/srand and game random/crandom.
pub struct GameRandom {
    seed: i32,
}

impl GameRandom {
    pub fn new(seed: i64) -> Self {
        let mut random = Self { seed: 0 };
        random.reset(seed);
        random
    }

    pub fn seed(&self) -> i32 {
        self.seed
    }

    pub fn reset(&mut self, seed: i64) {
        let safe = seed
            .checked_abs()
            .is_some_and(|absolute| absolute <= 9_007_199_254_740_991);
        if !safe {
            panic!("Game random seed must be a safe integer");
        }
        self.seed = seed as i32;
    }

    pub fn rand(&mut self) -> i32 {
        self.seed = q_rand(self.seed);
        self.seed & 0x7fff
    }

    pub fn random(&mut self) -> f64 {
        let draw = self.rand() as f64 / 0x7fff as f64;
        draw as f32 as f64
    }

    pub fn crandom(&mut self) -> f64 {
        let middle = (self.random() - 0.5) as f32 as f64;
        let doubled = 2.0 * middle;
        doubled as f32 as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn format_js_number(value: f64) -> String {
        if value.is_nan() {
            return "NaN".to_string();
        }
        if value == f64::INFINITY {
            return "Infinity".to_string();
        }
        if value == f64::NEG_INFINITY {
            return "-Infinity".to_string();
        }
        if value == 0.0 {
            return "0".to_string();
        }
        format!("{value}")
    }

    fn run_case(case: &gamenum_goldens::GameNumCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "game-atof" => {
                for (i, text) in [
                    "",
                    " ",
                    "42",
                    "-7.5",
                    "+.5",
                    ".5",
                    "1.2.3",
                    "abc",
                    "  12x34",
                    "0.1",
                    "1e5",
                    "3.14xyz",
                    "-.25",
                    "00012",
                    "12 ",
                    "1.",
                    ".",
                    "-",
                    "0x10",
                    "5 6",
                    "é5",
                    "5é6",
                    "123456789012345",
                    &"9".repeat(40),
                    "0.30000001192092896",
                ]
                .iter()
                .enumerate()
                {
                    obs.push((format!("atof{i}"), format_js_number(game_atof(text))));
                }
            }
            "game-atoi" => {
                for (i, text) in [
                    "",
                    "42",
                    "-42",
                    "  +123x",
                    "2147483648",
                    "99999999999999999999",
                    "0.9",
                    "abc",
                    "-2147483649",
                    "2147483647",
                ]
                .iter()
                .enumerate()
                {
                    obs.push((format!("atoi{i}"), game_atoi(text).to_string()));
                }
            }
            "game-scan" => {
                let cases: [(&str, usize); 11] = [
                    (".5", usize::MAX),
                    ("5.5", usize::MAX),
                    (" 7", usize::MAX),
                    ("", usize::MAX),
                    ("abc", usize::MAX),
                    ("9", 3),
                    ("12.34 rest", 2),
                    ("-.25", usize::MAX),
                    ("1.", usize::MAX),
                    ("7.5", usize::MAX),
                    ("5 6", usize::MAX),
                ];
                for (i, (text, offset)) in cases.iter().enumerate() {
                    let offset = if *offset == usize::MAX { 0 } else { *offset };
                    let scan = scan_game_float(text, offset);
                    obs.push((
                        format!("scan{i}"),
                        format!("{}@{}", format_js_number(scan.value), scan.next_offset),
                    ));
                }
            }
            "game-vec" => {
                for (i, text) in [
                    "1 2 3",
                    "4.5 -2 .25",
                    "10 20",
                    "a b c",
                    "  1.5   2",
                    "-0 0 5.25",
                ]
                .iter()
                .enumerate()
                {
                    let v = scan_game_vector(text);
                    obs.push((
                        format!("vec{i}"),
                        format!(
                            "{},{},{}",
                            format_js_number(v.x as f64),
                            format_js_number(v.y as f64),
                            format_js_number(v.z as f64)
                        ),
                    ));
                }
            }
            "game-random" => {
                let mut random = GameRandom::new(0);
                let mut seq: Vec<String> = Vec::new();
                for _ in 0..10 {
                    seq.push(random.rand().to_string());
                }
                seq.push(format!("seed={}", random.seed()));
                random.reset(42);
                for _ in 0..5 {
                    seq.push(format_js_number(random.random()));
                }
                seq.push(format!("seed={}", random.seed()));
                random.reset(-1);
                for _ in 0..5 {
                    seq.push(format_js_number(random.crandom()));
                }
                seq.push(format!("seed={}", random.seed()));
                random.reset(1099511627776);
                seq.push(format!("seed={}", random.seed()));
                seq.push(random.rand().to_string());
                for (i, value) in seq.iter().enumerate() {
                    obs.push((format!("g{i}"), value.clone()));
                }
            }
            "game-random-seed-unsafe" => {
                let outcome = std::panic::catch_unwind(|| GameRandom::new(9007199254740992i64));
                let message = match outcome {
                    Ok(_) => "none".to_string(),
                    Err(payload) => {
                        if let Some(text) = payload.downcast_ref::<&str>() {
                            (*text).to_string()
                        } else if let Some(text) = payload.downcast_ref::<String>() {
                            text.clone()
                        } else {
                            "panic".to_string()
                        }
                    }
                };
                obs.push(("error".to_string(), message));
            }
            _ => {}
        }
        obs
    }

    #[test]
    fn gamenum_goldens() {
        for &case in gamenum_goldens::GAMENUM_CASES {
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "gamenum case {}", case.name);
        }
    }
}
