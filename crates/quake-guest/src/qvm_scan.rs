// SPDX-License-Identifier: GPL-2.0-or-later
//! Guest scanf pure kernel.
//! Port of the pure parts of `src/guest/runtime/common/format/scan.ts`:
//! directive parsing and direct decimal-to-binary conversion (which avoids
//! binary64 to binary32 double rounding).

use quake_foundation::biguint::BigUint;

use crate::floating::{
    self, BinaryValue, Rounding,
};

/// Parsed scanf directive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanDirective {
    Space,
    Literal { value: u8 },
    Number {
        code: ScanCode,
        width: usize,
        suppressed: bool,
        bytes: usize,
    },
}

/// Numeric conversion code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanCode {
    Decimal,
    Auto,
    Float,
}

fn is_space(value: u8) -> bool {
    matches!(value, b'\t' | b'\n' | 0x0b | 0x0c | b'\r' | b' ')
}

fn is_digit(value: u8) -> bool {
    value.is_ascii_digit()
}

/// Parse a scanf format string into directives.
pub fn parse_directives(format: &str) -> Result<Vec<ScanDirective>, String> {
    let bytes = format.as_bytes();
    let mut result = Vec::new();
    let mut index = 0usize;
    while index < bytes.len() {
        let value = bytes[index];
        index += 1;
        if is_space(value) {
            result.push(ScanDirective::Space);
            continue;
        }
        if value != b'%' {
            result.push(ScanDirective::Literal { value });
            continue;
        }
        if index < bytes.len() && bytes[index] == b'%' {
            index += 1;
            result.push(ScanDirective::Literal { value: b'%' });
            continue;
        }
        let suppressed = index < bytes.len() && bytes[index] == b'*';
        if suppressed {
            index += 1;
        }
        let mut digits = String::new();
        while index < bytes.len() && is_digit(bytes[index]) {
            digits.push(bytes[index] as char);
            index += 1;
        }
        let width = if digits.is_empty() {
            usize::MAX
        } else {
            digits.parse::<usize>().map_err(|_| {
                "invalid numeric scanf field width".to_string()
            })?
        };
        if width == 0 {
            return Err("invalid numeric scanf field width".to_string());
        }
        let long = index < bytes.len() && bytes[index] == b'l';
        if long {
            index += 1;
        }
        let code = if index < bytes.len() {
            bytes[index] as char
        } else {
            '\0'
        };
        index += 1;
        if "fFeEgG".contains(code) {
            result.push(ScanDirective::Number {
                code: ScanCode::Float,
                width,
                suppressed,
                bytes: if long { 8 } else { 4 },
            });
        } else if (code == 'd' || code == 'i') && !long {
            result.push(ScanDirective::Number {
                code: if code == 'd' {
                    ScanCode::Decimal
                } else {
                    ScanCode::Auto
                },
                width,
                suppressed,
                bytes: 4,
            });
        } else {
            return Err(format!("unsupported scanf conversion in {format}"));
        }
    }
    Ok(result)
}

fn format_for(width: u32) -> floating::BinaryFormat {
    match width {
        32 => floating::BINARY32,
        64 => floating::BINARY64,
        _ => floating::BINARY80,
    }
}

/// Convert decimal directly to the destination precision.
pub fn decimal_bytes(token: &str, bytes: usize) -> Vec<u8> {
    let sign: floating::Sign = if token.starts_with('-') { 1 } else { 0 };
    let unsigned = token.trim_start_matches(['+', '-']);
    let lowered = unsigned.to_lowercase();
    let parts: Vec<&str> = lowered.split('e').collect();
    let mantissa = parts.first().copied().unwrap_or("");
    let dot = mantissa.find('.');
    let digits = mantissa.replace('.', "").trim_start_matches('0').to_string();
    let exponent = parts.get(1).copied().unwrap_or("0").parse::<i64>().unwrap_or(0)
        - dot.map(|position| (mantissa.len() - position - 1) as i64).unwrap_or(0);
    let width = if bytes == 4 { 32 } else { 64 };
    if digits.is_empty() {
        return floating::write_bits(
            &floating::encode_binary(&floating::zero(sign), width),
            bytes,
        );
    }
    if exponent + digits.len() as i64 > 400 {
        return floating::write_bits(
            &floating::encode_binary(&BinaryValue::Infinity { sign }, width),
            bytes,
        );
    }
    if exponent + (digits.len() as i64) < -400 {
        return floating::write_bits(
            &floating::encode_binary(&floating::zero(sign), width),
            bytes,
        );
    }
    let coefficient = {
        let mut value = BigUint::zero();
        for byte in digits.bytes() {
            value = value
                .mul(&BigUint::from_u64(10))
                .add(&BigUint::from_u64((byte - b'0') as u64));
        }
        value
    };
    let power = {
        let mut result = BigUint::from_u64(1);
        let count = exponent.unsigned_abs() as usize;
        for _ in 0..count {
            result = result.mul(&BigUint::from_u64(10));
        }
        result
    };
    let (numerator, denominator) = if exponent >= 0 {
        (coefficient.mul(&power), BigUint::from_u64(1))
    } else {
        (coefficient, power)
    };
    let rounded = floating::round_rational(
        sign,
        &numerator,
        &denominator,
        0,
        format_for(width),
        Rounding::Nearest,
    );
    floating::write_bits(&floating::encode_binary(&rounded.value, width), bytes)
}

/// Validate and parse a scanf integer token (returns the magnitude).
pub fn scan_integer(token: &str, code: ScanCode) -> Option<BigUint> {
    let valid = match (code, token) {
        (ScanCode::Decimal, _) => token
            .trim_start_matches(['+', '-'])
            .chars()
            .all(|c| c.is_ascii_digit())
            && !token.trim_start_matches(['+', '-']).is_empty(),
        (ScanCode::Auto, _) => {
            regex_lite_integer(token)
        }
        (ScanCode::Float, _) => false,
    };
    if !valid {
        return None;
    }
    let unsigned = token.trim_start_matches(['+', '-']);
    let parsed = if code == ScanCode::Auto && unsigned.starts_with("0x") {
        u128::from_str_radix(&unsigned[2..], 16).ok()
    } else if code == ScanCode::Auto
        && unsigned.len() > 1
        && unsigned.starts_with('0')
        && unsigned.chars().all(|c| ('0'..='7').contains(&c))
    {
        u128::from_str_radix(unsigned, 8).ok()
    } else {
        unsigned.parse::<u128>().ok()
    };
    parsed.map(BigUint::from_u128)
}

fn regex_lite_integer(token: &str) -> bool {
    let body = token.trim_start_matches(['+', '-']);
    if body.is_empty() {
        return false;
    }
    if body.starts_with("0x") || body.starts_with("0X") {
        return body[2..].chars().all(|c| c.is_ascii_hexdigit())
            && body.len() > 2;
    }
    body.chars().all(|c| c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_directives() {
        let directives = parse_directives(" %d %lf %% x").unwrap();
        assert_eq!(
            directives,
            vec![
                ScanDirective::Space,
                ScanDirective::Number {
                    code: ScanCode::Decimal,
                    width: usize::MAX,
                    suppressed: false,
                    bytes: 4,
                },
                ScanDirective::Space,
                ScanDirective::Number {
                    code: ScanCode::Float,
                    width: usize::MAX,
                    suppressed: false,
                    bytes: 8,
                },
                ScanDirective::Space,
                ScanDirective::Literal { value: b'%' },
                ScanDirective::Space,
                ScanDirective::Literal { value: b'x' },
            ]
        );
    }

    #[test]
    fn rejects_bad_conversions() {
        assert!(parse_directives("%s").is_err());
        assert!(parse_directives("%0d").is_err());
        assert!(parse_directives("%ld").is_err());
    }

    #[test]
    fn converts_decimal_directly() {
        // 1.5 in binary32: 0x3FC00000 little-endian.
        assert_eq!(decimal_bytes("1.5", 4), vec![0x00, 0x00, 0xC0, 0x3F]);
        // -2.0 in binary64.
        let bytes = decimal_bytes("-2", 8);
        assert_eq!(bytes.len(), 8);
        assert_eq!(bytes[7], 0xC0);
    }

    #[test]
    fn parses_scan_integers() {
        assert!(scan_integer("42", ScanCode::Decimal).is_some());
        assert!(scan_integer("0x1F", ScanCode::Auto).is_some());
        assert!(scan_integer("017", ScanCode::Auto).is_some());
        assert!(scan_integer("8", ScanCode::Auto).is_some());
        assert!(scan_integer("", ScanCode::Decimal).is_none());
        assert!(scan_integer("12a", ScanCode::Decimal).is_none());
    }
}
