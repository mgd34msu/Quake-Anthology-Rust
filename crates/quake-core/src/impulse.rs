// SPDX-License-Identifier: GPL-2.0-or-later
//! `cl_input.c` impulse parsing.
//! Port of `src/input/impulse.ts` (`Q_atoi`, `IN_Impulse`, `MSG_WriteByte`
//! low-byte semantics, plus the JS `Number`/`parseInt` paths).

use quake_contracts::common::CommandDialect;

fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{0009}'
            | '\u{000B}'
            | '\u{000C}'
            | '\u{0020}'
            | '\u{00A0}'
            | '\u{FEFF}'
            | '\u{1680}'
            | '\u{2000}'
            ..='\u{200A}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{000A}'
                | '\u{000D}'
                | '\u{2028}'
                | '\u{2029}'
    )
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

/// `Number(text)` per the ECMAScript string-to-number grammar: empty is
/// zero, `Infinity` spellings are case-sensitive, hex/binary/octal take no
/// sign, and everything else is a full decimal literal.
pub fn js_number(text: &str) -> f64 {
    let trimmed = js_trim(text);
    if trimmed.is_empty() {
        return 0.0;
    }
    match trimmed {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    if let Some(radix) = unsigned_integer_radix(trimmed) {
        return parse_unsigned_digits(&trimmed[2..], radix).unwrap_or(f64::NAN);
    }
    if is_js_decimal(trimmed) {
        if let Ok(value) = trimmed.parse::<f64>() {
            return value;
        }
    }
    f64::NAN
}

fn unsigned_integer_radix(text: &str) -> Option<u32> {
    if text.len() < 3 {
        return None;
    }
    let bytes = text.as_bytes();
    if bytes[0] != b'0' {
        return None;
    }
    match bytes[1] {
        b'x' | b'X' => Some(16),
        b'b' | b'B' => Some(2),
        b'o' | b'O' => Some(8),
        _ => None,
    }
}

fn parse_unsigned_digits(digits: &str, radix: u32) -> Option<f64> {
    if digits.is_empty() {
        return None;
    }
    let bytes = digits.as_bytes();
    if bytes.iter().any(|b| !b.is_ascii_alphanumeric()) {
        return None;
    }
    let chunk = digits.chars().count();
    if chunk <= 32 {
        // u128 covers 32 hex digits; binary needs 128 digits for the same
        // bound, octal 42 — only exactness for short forms matters here.
        let max_digits = match radix {
            16 => 32,
            2 => 128,
            8 => 42,
            _ => 0,
        };
        if chunk <= max_digits {
            let mut value: u128 = 0;
            for digit in digits.chars() {
                value = value
                    .checked_mul(radix as u128)?
                    .checked_add(digit.to_digit(radix)? as u128)?;
            }
            return Some(value as f64);
        }
    }
    let mut value = 0.0f64;
    for digit in digits.chars() {
        value = value * radix as f64 + digit.to_digit(radix)? as f64;
    }
    Some(value)
}

fn is_js_decimal(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut index = 0usize;
    if index < bytes.len() && (bytes[index] == b'+' || bytes[index] == b'-') {
        index += 1;
    }
    let start = index;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }
    let integer_digits = index - start;
    let mut fraction_digits = 0usize;
    if index < bytes.len() && bytes[index] == b'.' {
        index += 1;
        let fraction_start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        fraction_digits = index - fraction_start;
    }
    if integer_digits + fraction_digits == 0 {
        return false;
    }
    if index < bytes.len() && (bytes[index] == b'e' || bytes[index] == b'E') {
        index += 1;
        if index < bytes.len() && (bytes[index] == b'+' || bytes[index] == b'-') {
            index += 1;
        }
        let exponent_start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        if index == exponent_start {
            return false;
        }
    }
    index == bytes.len()
}

/// `Number.parseInt(text, 10)`: leading whitespace, one sign, digit prefix,
/// `NaN` when there is no digit.
pub fn js_parse_int_10(text: &str) -> f64 {
    let trimmed = js_trim_start(text);
    let bytes = trimmed.as_bytes();
    let mut index = 0usize;
    let mut sign = 1.0;
    if index < bytes.len() && (bytes[index] == b'+' || bytes[index] == b'-') {
        if bytes[index] == b'-' {
            sign = -1.0;
        }
        index += 1;
    }
    let digit_start = index;
    let mut value = 0.0f64;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        value = value * 10.0 + (bytes[index] - b'0') as f64;
        index += 1;
    }
    if index == digit_start {
        return f64::NAN;
    }
    sign * value
}

fn js_trim_start(text: &str) -> &str {
    text.trim_start_matches(is_js_whitespace)
}

/// ECMAScript `ToInt32(x) & 255` for an accumulated `f64`; non-finite is 0.
fn masked_byte(value: f64) -> u32 {
    if value.is_nan() || value.is_infinite() {
        return 0;
    }
    let modulo = 4294967296.0f64;
    let mut rest = value.abs() % modulo;
    if value < 0.0 && rest != 0.0 {
        rest = modulo - rest;
    }
    (rest as u64) as u32 & 255
}

fn quake_integer(text: &str) -> f64 {
    let codes: Vec<u32> = text.chars().map(|c| c as u32).collect();
    let mut offset = 0usize;
    let mut sign = 1i32;
    if codes.first() == Some(&45) {
        offset = 1;
        sign = -1;
    }
    if codes.get(offset) == Some(&48) && matches!(codes.get(offset + 1), Some(120) | Some(88)) {
        let mut value = 0i32;
        let mut index = offset + 2;
        while let Some(code) = codes.get(index) {
            let digit = if (48..=57).contains(code) {
                code - 48
            } else if (97..=102).contains(code) {
                code - 97 + 10
            } else if (65..=70).contains(code) {
                code - 65 + 10
            } else {
                break;
            };
            value = value.wrapping_shl(4).wrapping_add(digit as i32);
            index += 1;
        }
        return (sign.wrapping_mul(value) & 255) as u32 as f64;
    }
    if codes.get(offset) == Some(&39) {
        let code = codes.get(offset + 1).copied().unwrap_or(0);
        return (sign.wrapping_mul(code as i32) & 255) as u32 as f64;
    }
    let mut value = 0.0f64;
    let mut index = offset;
    while let Some(code) = codes.get(index) {
        if !(48..=57).contains(code) {
            break;
        }
        value = value * 10.0 + (code - 48) as f64;
        index += 1;
    }
    masked_byte(sign as f64 * value) as f64
}

/// `cl_input.c` `IN_Impulse` dispatcher.
pub fn parse_impulse(text: &str, dialect: CommandDialect) -> f64 {
    match dialect {
        CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld => quake_integer(text),
        CommandDialect::Q2Classic => masked_byte(js_parse_int_10(text)) as f64,
        CommandDialect::Q2Rerelease | CommandDialect::Q3 => js_number(text),
    }
}
