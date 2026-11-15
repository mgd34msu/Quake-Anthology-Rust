// SPDX-License-Identifier: GPL-2.0-or-later
//! Error-free fast double arithmetic for SSE/x87 fast paths.
//! Port of `src/guest/floating-point/fast-arithmetic.ts` (Dekker/Knuth
//! error terms inside a safe exponent window).

use quake_foundation::{load_f64_le, load_u32_le, store_f64_le, store_u32_le};

/// Result cell for `fastArithmetic` (`fastResult` in TS).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FastResult {
    pub value: f64,
    pub error: f64,
}

fn window_low() -> f64 {
    2f64.powi(-200)
}

fn window_high() -> f64 {
    2f64.powi(200)
}

fn result_low() -> f64 {
    2f64.powi(-1000)
}

fn result_high() -> f64 {
    2f64.powi(1000)
}

/// `inWindow`.
pub fn in_window(value: f64) -> bool {
    if value == 0.0 {
        return true;
    }
    let magnitude = value.abs();
    magnitude >= window_low() && magnitude <= window_high()
}

const SPLIT: f64 = 134217729.0;

fn product_error(a: f64, b: f64, product: f64) -> f64 {
    let ca = SPLIT * a;
    let ah = ca - (ca - a);
    let al = a - ah;
    let cb = SPLIT * b;
    let bh = cb - (cb - b);
    let bl = b - bh;
    ah * bh - product + ah * bl + al * bh + al * bl
}

/// `fastArithmetic`: operation 0 add, 1 multiply, 2 subtract, 3 divide.
/// Returns the error-free result or `None` when the exact path is required.
pub fn fast_arithmetic(operation: u32, a: f64, b: f64) -> Option<FastResult> {
    if !in_window(a) || !in_window(b) {
        return None;
    }
    let (result, error) = if operation == 0 || operation == 2 {
        let y = if operation == 0 { b } else { -b };
        let result = a + y;
        let virtual_ = result - a;
        (result, a - (result - virtual_) + (y - virtual_))
    } else if operation == 1 {
        let result = a * b;
        (result, product_error(a, b, result))
    } else {
        if b == 0.0 {
            return None;
        }
        let result = a / b;
        let product = result * b;
        let remainder = a - product - product_error(result, b, product);
        (
            result,
            if remainder == 0.0 {
                0.0
            } else if (remainder > 0.0) == (b > 0.0) {
                1.0
            } else {
                -1.0
            },
        )
    };
    if result != 0.0 {
        let magnitude = result.abs();
        if magnitude < result_low() || magnitude > result_high() {
            return None;
        }
    }
    Some(FastResult {
        value: result,
        error,
    })
}

/// `extendedToDouble`: exact-window extended register (10 bytes) to double.
pub fn extended_to_double(registers: &[u8], slot: usize) -> f64 {
    let base = slot * 10;
    let high = load_u32_le(registers, base + 4);
    let low = load_u32_le(registers, base);
    let exponent_word = (registers[base + 8] as u32) | ((registers[base + 9] as u32) << 8);
    let sign = exponent_word >> 15;
    let exponent = exponent_word & 0x7fff;
    if exponent == 0 && high == 0 && low == 0 {
        return if sign == 1 { -0.0 } else { 0.0 };
    }
    if !(16383 - 200..=16383 + 200).contains(&exponent)
        || (high & 0x8000_0000) == 0
        || (low & 0x7ff) != 0
    {
        return f64::NAN;
    }
    let fraction_high = (high >> 11) & 0xf_ffff;
    let fraction_low = ((high << 21) | (low >> 11)) as u32;
    let mut bytes = [0u8; 8];
    store_u32_le(&mut bytes, 0, fraction_low);
    // TS does exponent math in f64 (no underflow); mirror with i64 here.
    let double_exponent = (exponent as i64 - 16383 + 1023) as u32;
    store_u32_le(
        &mut bytes,
        4,
        (sign << 31) | (double_exponent << 20) | fraction_high,
    );
    load_f64_le(&bytes, 0)
}

/// `doubleToExtended`: finite double into a 10-byte x87 register.
pub fn double_to_extended(registers: &mut [u8], slot: usize, value: f64) {
    let base = slot * 10;
    let mut bytes = [0u8; 8];
    store_f64_le(&mut bytes, 0, value);
    let low = load_u32_le(&bytes, 0);
    let high = load_u32_le(&bytes, 4);
    let sign = high >> 31;
    let exponent = (high >> 20) & 0x7ff;
    if value == 0.0 {
        registers[base..base + 10].fill(0);
        registers[base + 9] = (sign << 7) as u8;
        return;
    }
    let mantissa_high = 0x8000_0000u32 | ((high & 0xf_ffff) << 11) | (low >> 21);
    store_u32_le(registers, base, (low << 11) as u32);
    store_u32_le(registers, base + 4, mantissa_high);
    let biased = exponent as i64 - 1023 + 16383;
    registers[base + 8] = (biased & 0xff) as u8;
    registers[base + 9] = ((sign << 7) as u64 | (biased as u64 >> 8)) as u8;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unhex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    fn hex_double(value: f64) -> String {
        let mut bytes = [0u8; 8];
        store_f64_le(&mut bytes, 0, value);
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn from_hex_double(text: &str) -> f64 {
        let bytes = unhex(text);
        load_f64_le(&bytes, 0)
    }

    include!("fast_arithmetic_goldens.rs");

    #[test]
    fn arithmetic_matches_oracle() {
        for (operation, a_hex, b_hex, want_ok, want_value, want_error) in arith_cases() {
            let got = fast_arithmetic(operation, from_hex_double(a_hex), from_hex_double(b_hex));
            assert_eq!(got.is_some(), want_ok, "op {operation}");
            if want_ok {
                let result = got.unwrap();
                assert_eq!(hex_double(result.value), want_value, "op {operation} value");
                assert_eq!(result.error, want_error, "op {operation} error");
            }
        }
    }

    #[test]
    fn window_matches_oracle() {
        for (hex, want) in window_cases() {
            assert_eq!(in_window(from_hex_double(hex)), want, "window {hex}");
        }
    }

    #[test]
    fn extended_round_trips_match_oracle() {
        for (mem, note, want_value, want_bytes) in ext_cases() {
            let mut registers = vec![0u8; 80];
            let bytes = unhex(mem);
            registers[..bytes.len()].copy_from_slice(&bytes);
            let value = extended_to_double(&registers, 0);
            assert_eq!(hex_double(value), want_value, "ext {note}");
            if !want_bytes.is_empty() {
                let mut round = vec![0u8; 80];
                double_to_extended(&mut round, 0, value);
                let hex: String = round[..10]
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect();
                assert_eq!(hex, want_bytes, "ext roundtrip {note}");
            }
        }
    }
}
