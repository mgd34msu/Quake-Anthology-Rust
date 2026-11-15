// SPDX-License-Identifier: GPL-2.0-or-later
//! scanf directives + decimal conversion helpers.
//! Port of `src/guest/runtime/common/format/scan.ts` (pure halves;
//! the memory-bound scan driver stays host-bound).

/// `UnsupportedGuestScan`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnsupportedGuestScan;

impl std::fmt::Display for UnsupportedGuestScan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("UnsupportedGuestScan")
    }
}

impl std::error::Error for UnsupportedGuestScan {}

/// Scan directive kinds.
#[derive(Clone, Debug, PartialEq)]
pub enum ScanDirective {
    Space,
    Literal { value: String },
    Number {
        code: ScanCode,
        width: usize,
        suppressed: bool,
        bytes: u8,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanCode {
    Decimal,
    AutoBase,
    Float,
}

fn whitespace(value: char) -> bool {
    matches!(value, '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ')
}

/// `directives`.
pub fn scan_directives(format: &str) -> Result<Vec<ScanDirective>, UnsupportedGuestScan> {
    let mut result = Vec::new();
    let mut chars = format.chars().peekable();
    while let Some(value) = chars.next() {
        if whitespace(value) {
            result.push(ScanDirective::Space);
            continue;
        }
        if value != '%' {
            result.push(ScanDirective::Literal { value: value.to_string() });
            continue;
        }
        if chars.peek() == Some(&'%') {
            chars.next();
            result.push(ScanDirective::Literal { value: "%".to_string() });
            continue;
        }
        let suppressed = if chars.peek() == Some(&'*') {
            chars.next();
            true
        } else {
            false
        };
        let mut digits = String::new();
        while chars.peek().map_or(false, |ch| ch.is_ascii_digit()) {
            digits.push(chars.next().unwrap());
        }
        let width = if digits.is_empty() {
            usize::MAX
        } else {
            digits.parse::<usize>().map_err(|_| UnsupportedGuestScan)?
        };
        if width == 0 {
            return Err(UnsupportedGuestScan);
        }
        let long = if chars.peek() == Some(&'l') {
            chars.next();
            true
        } else {
            false
        };
        let Some(code) = chars.next() else {
            return Err(UnsupportedGuestScan);
        };
        match code {
            'f' | 'F' | 'e' | 'E' | 'g' | 'G' => result.push(ScanDirective::Number {
                code: ScanCode::Float,
                width,
                suppressed,
                bytes: if long { 8 } else { 4 },
            }),
            'd' | 'i' if !long => result.push(ScanDirective::Number {
                code: if code == 'd' { ScanCode::Decimal } else { ScanCode::AutoBase },
                width,
                suppressed,
                bytes: 4,
            }),
            _ => return Err(UnsupportedGuestScan),
        }
    }
    Ok(result)
}

fn zero_value(sign: bool) -> crate::floating::BinaryValue {
    crate::floating::zero(if sign { 1 } else { 0 })
}

/// `decimalBytes`: convert a decimal token directly to binary32/64
/// without double rounding.
pub fn decimal_bytes(token: &str, bytes: u8) -> Result<Vec<u8>, UnsupportedGuestScan> {
    let sign = token.starts_with('-');
    let unsigned = token.trim_start_matches(['+', '-']).to_lowercase();
    let parts: Vec<&str> = unsigned.split('e').collect();
    let mantissa = parts.first().copied().unwrap_or("");
    let dot = mantissa.find('.');
    let digits = mantissa.trim_start_matches('0').replace(['.', '+', ' '], "").trim_matches('.').to_string();
    let exponent: i64 = parts
        .get(1)
        .map(|part| part.parse::<i64>().unwrap_or(0))
        .unwrap_or(0)
        - dot.map_or(0, |index| (mantissa.len() - index - 1) as i64);
    let width = if bytes == 4 { 32 } else { 64 };
    let encode = |value: &crate::floating::BinaryValue| -> Vec<u8> {
        crate::floating::write_bits(&crate::floating::encode_binary(value, width), bytes as usize)
    };
    if digits.is_empty() || digits.chars().all(|ch| ch == '0') {
        return Ok(encode(&zero_value(sign)));
    }
    if (exponent + digits.len() as i64) > 400 {
        return Ok(encode(&crate::floating::BinaryValue::Infinity {
            sign: if sign { 1 } else { 0 },
        }));
    }
    if (exponent + digits.len() as i64) < -400 {
        return Ok(encode(&zero_value(sign)));
    }
    let mut coefficient = quake_foundation::biguint::BigUint::zero();
    let ten = quake_foundation::biguint::BigUint::from_u64(10);
    for byte in digits.as_bytes() {
        coefficient = coefficient
            .mul(&ten)
            .add(&quake_foundation::biguint::BigUint::from_u64((*byte - b'0') as u64));
    }
    let mut power = quake_foundation::biguint::BigUint::from_u64(1);
    for _ in 0..exponent.unsigned_abs() {
        power = power.mul(&ten);
    }
    let (numerator, denominator) = if exponent >= 0 {
        (coefficient.mul(&power), quake_foundation::biguint::BigUint::from_u64(1))
    } else {
        (coefficient, power)
    };
    let format = if width == 32 {
        crate::floating::BINARY32
    } else {
        crate::floating::BINARY64
    };
    let rounded = crate::floating::round_rational(
        if sign { 1 } else { 0 },
        &numerator,
        &denominator,
        0,
        format,
        crate::floating::Rounding::Nearest,
    );
    Ok(encode(&rounded.value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directive_parsing() {
        assert_eq!(scan_directives("%d").unwrap().len(), 1);
        assert_eq!(
            scan_directives("%*5f").unwrap(),
            vec![ScanDirective::Number { code: ScanCode::Float, width: 5, suppressed: true, bytes: 4 }]
        );
        assert_eq!(scan_directives("%%").unwrap(), vec![ScanDirective::Literal { value: "%".to_string() }]);
        assert!(scan_directives("%s").is_err());
        assert!(scan_directives("%0d").is_err());
        assert_eq!(
            scan_directives("%lf").unwrap()[0],
            ScanDirective::Number {
                code: ScanCode::Float,
                width: usize::MAX,
                suppressed: false,
                bytes: 8,
            }
        );
    }

    #[test]
    fn decimal_conversion() {
        let bytes = decimal_bytes("1.5", 4).unwrap();
        assert_eq!(bytes.len(), 4);
        assert_eq!(f32::from_le_bytes(bytes.clone().try_into().unwrap()), 1.5);
        let bytes = decimal_bytes("-2.5e3", 8).unwrap();
        assert_eq!(f64::from_le_bytes(bytes.try_into().unwrap()), -2500.0);
        let zero = decimal_bytes("0", 4).unwrap();
        assert_eq!(f32::from_le_bytes(zero.try_into().unwrap()), 0.0);
        let inf = decimal_bytes("1e500", 4).unwrap();
        assert!(f32::from_le_bytes(inf.try_into().unwrap()).is_infinite());
    }
}
