// SPDX-License-Identifier: GPL-2.0-or-later
//! Numeric semantics from q_math.c, q_shared.h, vm_interpreted.c.
//! Port of `src/core/numeric.ts`.
//!
//! Copyright (C) 1999-2005 Id Software, Inc. GPL-2.0-or-later.

use quake_contracts::numeric::{NumericProfile, RandomState};

use crate::random::RandomStep;

#[inline]
pub fn int32(value: f64) -> i32 {
    value as i32
}

#[inline]
pub fn uint32(value: f64) -> u32 {
    value as u32
}

#[inline]
pub fn float32(value: f64) -> f32 {
    (value as f32) as f32
}

/// QVM CVFI4 consumes binary32 and returns INT_MIN for NaN/out-of-range.
pub fn qvm_float_to_int(value: f64) -> i32 {
    let stored = value as f32 as f64;
    if stored >= -2147483648.0 && stored < 2147483648.0 {
        (stored.trunc() as i64) as i32
    } else {
        i32::MIN
    }
}

pub fn checked_float_to_int(value: f64) -> i32 {
    let integer = value.trunc() as i64;
    if !value.is_finite() || integer < i32::MIN as i64 || integer > i32::MAX as i64 {
        panic!("Float-to-int conversion is outside the defined signed 32-bit range");
    }
    integer as i32
}

#[inline]
pub fn float32_to_bits(value: f32) -> u32 {
    value.to_bits()
}

/// Returns the uint64 bit pattern of a binary64 value.
#[inline]
pub fn float64_bits(value: f64) -> u64 {
    value.to_bits()
}
#[inline]
pub fn bits_to_float32(bits: u32) -> f32 {
    f32::from_bits(bits)
}

/// Returns the updated seed produced by Quake's Q_rand.
pub fn q_rand(seed: i32) -> i32 {
    69069i32.wrapping_mul(seed).wrapping_add(1)
}

/// Performs one Q_rand update and returns Quake's [0, 1) random fraction.
pub fn q_random(seed: i32) -> RandomStep {
    let next_seed = q_rand(seed);
    RandomStep {
        seed: next_seed,
        value: ((next_seed & 0xffff) as f64) / 65536.0,
    }
}

/// Performs one Q_rand update and returns Quake's [-1, 1) random fraction.
pub fn q_crandom(seed: i32) -> RandomStep {
    let step = q_random(seed);
    RandomStep {
        seed: step.seed,
        value: 2.0 * (step.value - 0.5),
    }
}

/// Select once per arithmetic owner. Stateless closures over the profile.
pub struct NumericOperations {
    pub profile: NumericProfile,
}

impl NumericOperations {
    pub fn new(profile: NumericProfile) -> Self {
        match &profile.arithmetic {
            quake_contracts::numeric::ArithmeticProfile::Binary32 => {}
            quake_contracts::numeric::ArithmeticProfile::DonorBinary64 { .. } => {}
            quake_contracts::numeric::ArithmeticProfile::Sse {
                flush_to_zero,
                denormals_are_zero,
            } => {
                if *flush_to_zero || *denormals_are_zero {
                    panic!(
                        "Numeric profile {} requires an SSE arithmetic backend",
                        profile.id
                    );
                }
            }
            quake_contracts::numeric::ArithmeticProfile::X87 { .. } => {
                panic!(
                    "Numeric profile {} requires an x87 arithmetic backend",
                    profile.id
                );
            }
        }
        Self { profile }
    }

    pub fn store(&self, value: f64) -> f32 {
        value as f32
    }
    pub fn add(&self, left: f32, right: f32) -> f32 {
        match &self.profile.arithmetic {
            quake_contracts::numeric::ArithmeticProfile::Binary32
            | quake_contracts::numeric::ArithmeticProfile::Sse { .. } => left + right,
            quake_contracts::numeric::ArithmeticProfile::DonorBinary64 { .. } => {
                (left as f64 + right as f64) as f32
            }
            _ => unreachable!(),
        }
    }
    pub fn subtract(&self, left: f32, right: f32) -> f32 {
        match &self.profile.arithmetic {
            quake_contracts::numeric::ArithmeticProfile::Binary32
            | quake_contracts::numeric::ArithmeticProfile::Sse { .. } => left - right,
            quake_contracts::numeric::ArithmeticProfile::DonorBinary64 { .. } => {
                (left as f64 - right as f64) as f32
            }
            _ => unreachable!(),
        }
    }
    pub fn multiply(&self, left: f32, right: f32) -> f32 {
        match &self.profile.arithmetic {
            quake_contracts::numeric::ArithmeticProfile::Binary32
            | quake_contracts::numeric::ArithmeticProfile::Sse { .. } => left * right,
            quake_contracts::numeric::ArithmeticProfile::DonorBinary64 { .. } => {
                (left as f64 * right as f64) as f32
            }
            _ => unreachable!(),
        }
    }
    pub fn divide(&self, left: f32, right: f32) -> f32 {
        match &self.profile.arithmetic {
            quake_contracts::numeric::ArithmeticProfile::Binary32
            | quake_contracts::numeric::ArithmeticProfile::Sse { .. } => left / right,
            quake_contracts::numeric::ArithmeticProfile::DonorBinary64 { .. } => {
                (left as f64 / right as f64) as f32
            }
            _ => unreachable!(),
        }
    }
    pub fn square_root(&self, value: f32) -> f32 {
        match &self.profile.arithmetic {
            quake_contracts::numeric::ArithmeticProfile::Binary32
            | quake_contracts::numeric::ArithmeticProfile::Sse { .. } => value.sqrt(),
            quake_contracts::numeric::ArithmeticProfile::DonorBinary64 { .. } => {
                (value as f64).sqrt() as f32
            }
            _ => unreachable!(),
        }
    }
    pub fn to_int32(&self, value: f64) -> i32 {
        match self.profile.float_to_int {
            quake_contracts::numeric::FloatToIntProfile::CheckedCTruncation => {
                checked_float_to_int(value)
            }
            _ => qvm_float_to_int(value),
        }
    }
}

/// Q_rand state is owned by the caller's session or module, never process-global.
pub struct Q3Random {
    seed: i32,
    draws: u64,
}

impl Q3Random {
    pub fn new(seed: i32) -> Self {
        Self { seed, draws: 0 }
    }
    pub fn with_draws(seed: i32, draws: u64) -> Self {
        Self { seed, draws }
    }
    pub fn next_integer(&mut self) -> i32 {
        self.seed = q_rand(self.seed);
        self.draws += 1;
        self.seed
    }
    pub fn next_unit(&mut self) -> f64 {
        (self.next_integer() & 0xffff) as f64 / 65536.0
    }
    pub fn checkpoint(&self) -> RandomState {
        RandomState::Q3Lcg {
            seed: self.seed,
            draws: self.draws,
        }
    }
    pub fn restore(state: &RandomState) -> Self {
        match state {
            RandomState::Q3Lcg { seed, draws } => Self {
                seed: *seed,
                draws: *draws,
            },
            _ => panic!("Q3Random restore requires q3-lcg state"),
        }
    }
}

impl quake_contracts::numeric::RandomSource for Q3Random {
    fn next_integer(&mut self) -> i32 {
        Q3Random::next_integer(self)
    }
    fn next_unit(&mut self) -> f64 {
        Q3Random::next_unit(self)
    }
    fn checkpoint(&self) -> RandomState {
        Q3Random::checkpoint(self)
    }
}

fn is_space(byte: u8) -> bool {
    byte == 32 || (9..=13).contains(&byte)
}

fn validate_byte_text(text: &str) {
    // TS checks charCode > 255; Rust &str is UTF-8, so check chars
    // (bytes are always <= 255 by construction).
    for (i, c) in text.chars().enumerate() {
        if (c as u32) > 255 {
            panic!("Native numbers require byte characters at {}", i);
        }
    }
}

/// Parse a source byte string with the observed i386 glibc atoi profile.
pub fn native_atoi(text: &str) -> i32 {
    validate_byte_text(text);
    let bytes = text.as_bytes();
    let mut offset = 0usize;
    while offset < bytes.len() && is_space(bytes[offset]) {
        offset += 1;
    }
    let mut negative = false;
    if offset < bytes.len() && (bytes[offset] == 43 || bytes[offset] == 45) {
        negative = bytes[offset] == 45;
        offset += 1;
    }
    let limit: u64 = if negative { 2147483648 } else { 2147483647 };
    let mut magnitude: u64 = 0;
    let mut overflow = false;
    while offset < bytes.len() {
        let byte = bytes[offset];
        if byte == 0 || !(48..=57).contains(&byte) {
            break;
        }
        let digit = (byte - 48) as u64;
        if !overflow {
            if magnitude > (limit - digit) / 10 {
                magnitude = limit;
                overflow = true;
            } else {
                magnitude = magnitude * 10 + digit;
            }
        }
        offset += 1;
    }
    if magnitude == 0 {
        return 0;
    }
    (if negative {
        -(magnitude as i64)
    } else {
        magnitude as i64
    }) as i32
}

fn lower_ascii(byte: u8) -> u8 {
    if (65..=90).contains(&byte) {
        byte + 32
    } else {
        byte
    }
}

fn matches_ascii_word(bytes: &[u8], offset: usize, word: &str) -> bool {
    if offset + word.len() > bytes.len() {
        return false;
    }
    for (i, wb) in word.bytes().enumerate() {
        let byte = bytes[offset + i];
        if byte == 0 || lower_ascii(byte) != wb {
            return false;
        }
    }
    true
}

fn digit_value(byte: u8, radix: u32) -> i32 {
    let v = if (48..=57).contains(&byte) {
        (byte - 48) as i32
    } else if (65..=70).contains(&byte) {
        (byte - 65 + 10) as i32
    } else if (97..=102).contains(&byte) {
        (byte - 97 + 10) as i32
    } else {
        return -1;
    };
    if v < radix as i32 {
        v
    } else {
        -1
    }
}

fn parse_nan_payload(text: &str, offset: usize) -> u64 {
    let bytes = text.as_bytes();
    if bytes.get(offset) != Some(&40) {
        return 0;
    }
    let mut end = offset + 1;
    while end < bytes.len() {
        let b = bytes[end];
        let ok =
            (48..=57).contains(&b) || (65..=90).contains(&b) || b == 95 || (97..=122).contains(&b);
        if !ok {
            break;
        }
        end += 1;
    }
    if bytes.get(end) != Some(&41) || end == offset + 1 {
        return 0;
    }
    let mut cursor = offset + 1;
    let mut radix: u32 = 10;
    if bytes.get(cursor) == Some(&48) {
        if (bytes.get(cursor + 1) == Some(&120) || bytes.get(cursor + 1) == Some(&88))
            && digit_value(*bytes.get(cursor + 2).unwrap_or(&0), 16) >= 0
        {
            radix = 16;
            cursor += 2;
        } else {
            radix = 8;
        }
    }
    let mut payload: u64 = 0;
    let mut saw_digit = false;
    while cursor < end {
        let digit = digit_value(bytes[cursor], radix);
        if digit < 0 {
            return 0;
        }
        saw_digit = true;
        if payload < u64::MAX {
            payload = payload
                .saturating_mul(radix as u64)
                .saturating_add(digit as u64);
        }
        cursor += 1;
    }
    if saw_digit {
        payload
    } else {
        0
    }
}

fn round_right_to_even(value: u64, shift: i32) -> u64 {
    if shift <= 0 {
        return value << ((-shift) as u32);
    }
    let shift = shift as u32;
    if shift >= 64 {
        return 0;
    }
    if shift == 64 {
        return if value == 0 { 0 } else { 1 };
    }
    let quotient = value >> shift;
    let remainder = value - (quotient << shift);
    let halfway = 1u64 << (shift - 1);
    if remainder > halfway || (remainder == halfway && (quotient & 1) != 0) {
        quotient + 1
    } else {
        quotient
    }
}

fn convert_hex(significand: u64, exponent2: i64, negative: bool) -> f64 {
    if significand == 0 {
        return if negative { -0.0 } else { 0.0 };
    }
    let bit_length = 64 - significand.leading_zeros() as i64;
    let mut binary_exponent = (bit_length - 1) + exponent2;
    if binary_exponent > 1023 {
        return if negative {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    if binary_exponent < -1075 {
        return if negative { -0.0 } else { 0.0 };
    }
    if binary_exponent >= -1022 {
        let mut rounded = round_right_to_even(significand, (bit_length - 53) as i32);
        if rounded == (1u64 << 53) {
            rounded >>= 1;
            binary_exponent += 1;
            if binary_exponent > 1023 {
                return if negative {
                    f64::NEG_INFINITY
                } else {
                    f64::INFINITY
                };
            }
        }
        let bits = if negative { 1u64 << 63 } else { 0 };
        let exponent_field = ((binary_exponent + 1023) as u64) << 52;
        let fraction = rounded - (1u64 << 52);
        return f64::from_bits(bits | exponent_field | fraction);
    }
    let subnormal_shift = exponent2 + 1074;
    let fraction = if subnormal_shift >= 0 {
        significand << (subnormal_shift as u32)
    } else {
        round_right_to_even(significand, (-subnormal_shift) as i32)
    };
    if fraction == 0 {
        return if negative { -0.0 } else { 0.0 };
    }
    if fraction == (1u64 << 52) {
        let bits = if negative { 1u64 << 63 } else { 0 };
        return f64::from_bits(bits | (1u64 << 52));
    }
    let bits = if negative { 1u64 << 63 } else { 0 };
    f64::from_bits(bits | (fraction & 0x000F_FFFF_FFFF_FFFF))
}

fn parse_hex(text: &str, offset: usize, negative: bool) -> Option<f64> {
    let bytes = text.as_bytes();
    if bytes.get(offset) != Some(&48)
        || (bytes.get(offset + 1) != Some(&120) && bytes.get(offset + 1) != Some(&88))
    {
        return None;
    }
    let mut cursor = offset + 2;
    let mut significand: u64 = 0;
    let mut fraction_digits: i64 = 0;
    let mut after_point = false;
    let mut saw_point = false;
    let mut saw_digit = false;
    while cursor < bytes.len() {
        let b = bytes[cursor];
        let digit = digit_value(b, 16);
        if digit >= 0 {
            significand = significand.saturating_mul(16).saturating_add(digit as u64);
            if after_point {
                fraction_digits += 1;
            }
            saw_digit = true;
            cursor += 1;
        } else if b == 46 && !saw_point {
            saw_point = true;
            after_point = true;
            cursor += 1;
        } else {
            break;
        }
    }
    if !saw_digit {
        return None;
    }
    let mut parsed_exponent: i64 = 0;
    if bytes.get(cursor) == Some(&112) || bytes.get(cursor) == Some(&80) {
        let mut exponent_digits = cursor + 1;
        if bytes.get(exponent_digits) == Some(&43) || bytes.get(exponent_digits) == Some(&45) {
            exponent_digits += 1;
        }
        let first = *bytes.get(exponent_digits).unwrap_or(&0);
        if (48..=57).contains(&first) {
            let mut cur = cursor + 1;
            let mut neg = false;
            if bytes.get(cur) == Some(&43) || bytes.get(cur) == Some(&45) {
                neg = bytes.get(cur) == Some(&45);
                cur += 1;
            }
            let mut val: i64 = 0;
            while cur < bytes.len() && (48..=57).contains(&bytes[cur]) {
                val = val * 10 + (bytes[cur] - 48) as i64;
                cur += 1;
            }
            parsed_exponent = if neg { -val } else { val };
        }
    }
    Some(convert_hex(
        significand,
        parsed_exponent - fraction_digits * 4,
        negative,
    ))
}

/// Parse a C-locale source byte string with the observed glibc atof profile.
pub fn native_atof(text: &str) -> f64 {
    validate_byte_text(text);
    let bytes = text.as_bytes();
    let mut offset = 0usize;
    while offset < bytes.len() && is_space(bytes[offset]) {
        offset += 1;
    }
    let signed_start = offset;
    let mut negative = false;
    if offset < bytes.len() && (bytes[offset] == 43 || bytes[offset] == 45) {
        negative = bytes[offset] == 45;
        offset += 1;
    }
    if matches_ascii_word(bytes, offset, "inf") {
        return if negative {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    if matches_ascii_word(bytes, offset, "nan") {
        let _payload = parse_nan_payload(text, offset + 3);
        // Bun canonicalizes NaN; Rust does too, so only classification is observable.
        return f64::NAN;
    }
    if let Some(hex) = parse_hex(text, offset, negative) {
        return hex;
    }
    let mut cursor = offset;
    let mut saw_digit = false;
    while cursor < bytes.len() && (48..=57).contains(&bytes[cursor]) {
        saw_digit = true;
        cursor += 1;
    }
    if bytes.get(cursor) == Some(&46) {
        cursor += 1;
        while cursor < bytes.len() && (48..=57).contains(&bytes[cursor]) {
            saw_digit = true;
            cursor += 1;
        }
    }
    if !saw_digit {
        return 0.0;
    }
    if bytes.get(cursor) == Some(&101) || bytes.get(cursor) == Some(&69) {
        let mut exponent_digits = cursor + 1;
        if bytes.get(exponent_digits) == Some(&43) || bytes.get(exponent_digits) == Some(&45) {
            exponent_digits += 1;
        }
        let first = *bytes.get(exponent_digits).unwrap_or(&0);
        if (48..=57).contains(&first) {
            cursor = exponent_digits + 1;
            while cursor < bytes.len() && (48..=57).contains(&bytes[cursor]) {
                cursor += 1;
            }
        }
    }
    let slice = &text[signed_start..cursor];
    // C strtod fallback: Rust parse covers the decimal subset.
    slice.parse::<f64>().unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qrand_matches_ts() {
        assert_eq!(q_rand(1), 69070);
        assert_eq!(q_random(1).value, 3534 as f64 / 65536.0);
    }

    #[test]
    fn qvm_and_checked_conversions() {
        assert_eq!(qvm_float_to_int(2147483647.0), i32::MIN);
        assert_eq!(qvm_float_to_int(f64::NAN), i32::MIN);
        assert_eq!(qvm_float_to_int(-3.9), -3);
        assert_eq!(checked_float_to_int(2147483647.0), 2147483647);
        assert!(std::panic::catch_unwind(|| checked_float_to_int(f64::INFINITY)).is_err());
    }

    #[test]
    fn native_parsing() {
        assert_eq!(native_atoi(" -123tail"), -123);
        assert_eq!(native_atof("0x1.8p+2tail"), 6.0);
        assert!(native_atof("-0").is_sign_negative() && native_atof("-0") == 0.0);
    }

    #[test]
    fn q3_random_checkpoint_round_trips() {
        let mut random = Q3Random::new(1);
        assert_eq!(random.next_integer(), 69070);
        let saved = random.checkpoint();
        let continuation = (random.next_integer(), random.next_unit());
        let restored = Q3Random::restore(&saved);
        let mut restored = restored;
        assert_eq!(
            (restored.next_integer(), restored.next_unit()),
            continuation
        );
    }
}
