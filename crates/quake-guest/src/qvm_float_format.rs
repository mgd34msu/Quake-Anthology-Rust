// SPDX-License-Identifier: GPL-2.0-or-later
//! Guest float formatting.
//! Port of `src/guest/runtime/common/format/float.ts`
//! (`formatFloat`): decimal conversion rounds the guest binary
//! value itself, including x87 values beyond binary64.

use quake_foundation::biguint::BigUint;

use crate::floating::{BinaryValue, Rounding};

/// Format rounding mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatRounding {
    Nearest,
    Up,
    Down,
    Zero,
    LegacyNearest,
}

impl From<Rounding> for FormatRounding {
    fn from(value: Rounding) -> Self {
        match value {
            Rounding::Nearest => FormatRounding::Nearest,
            Rounding::Up => FormatRounding::Up,
            Rounding::Down => FormatRounding::Down,
            Rounding::Zero => FormatRounding::Zero,
        }
    }
}

fn pow10(count: usize) -> BigUint {
    let mut result = BigUint::from_u64(1);
    for _ in 0..count {
        result = result.mul(&BigUint::from_u64(10));
    }
    result
}

fn quotient(numerator: &BigUint, denominator: &BigUint, sign: i32, mode: FormatRounding) -> BigUint {
    let (value, remainder) = numerator.div_rem(denominator);
    let up = if remainder.is_zero() {
        false
    } else {
        match mode {
            FormatRounding::Nearest => {
                let doubled = remainder.mul(&BigUint::from_u64(2));
                match doubled.cmp_abs(denominator) {
                    std::cmp::Ordering::Greater => true,
                    std::cmp::Ordering::Equal => value.bit(0),
                    std::cmp::Ordering::Less => false,
                }
            }
            FormatRounding::LegacyNearest => {
                remainder.mul(&BigUint::from_u64(2)).cmp_abs(denominator)
                    != std::cmp::Ordering::Less
            }
            FormatRounding::Up => sign == 0,
            FormatRounding::Down => sign == 1,
            FormatRounding::Zero => false,
        }
    };
    if up {
        value.add(&BigUint::from_u64(1))
    } else {
        value
    }
}

fn ratio(coefficient: &BigUint, exponent: i32) -> (BigUint, BigUint) {
    if exponent >= 0 {
        (coefficient.shl(exponent as usize), BigUint::from_u64(1))
    } else {
        (coefficient.clone(), BigUint::from_u64(1).shl(-exponent as usize))
    }
}

fn scaled(coefficient: &BigUint, exponent: i32, sign: i32, places: i32, mode: FormatRounding) -> BigUint {
    let (numerator, denominator) = ratio(coefficient, exponent);
    if places >= 0 {
        quotient(
            &numerator.mul(&pow10(places as usize)),
            &denominator,
            sign,
            mode,
        )
    } else {
        quotient(
            &numerator,
            &denominator.mul(&pow10(-places as usize)),
            sign,
            mode,
        )
    }
}

fn digits_of(value: &BigUint) -> String {
    if value.is_zero() {
        return "0".to_string();
    }
    // Decimal digits via repeated division.
    let mut digits = Vec::new();
    let mut current = value.clone();
    while !current.is_zero() {
        let (quotient, remainder) = current.div_rem(&BigUint::from_u64(10));
        digits.push(b'0' + (remainder.low_u64() as u8));
        current = quotient;
    }
    digits.reverse();
    String::from_utf8(digits).unwrap()
}

fn decimal_exponent(coefficient: &BigUint, exponent: i32) -> i32 {
    if coefficient.is_zero() {
        return 0;
    }
    let (numerator, denominator) = ratio(coefficient, exponent);
    let mut exponent =
        digits_of(&numerator).len() as i32 - digits_of(&denominator).len() as i32;
    let scale = if exponent >= 0 {
        pow10(exponent as usize)
    } else {
        pow10(-exponent as usize)
    };
    let scaled_numerator = if exponent >= 0 {
        numerator.clone()
    } else {
        numerator.mul(&scale)
    };
    let scaled_denominator = if exponent >= 0 {
        denominator.mul(&scale)
    } else {
        denominator.clone()
    };
    if scaled_numerator.cmp_abs(&scaled_denominator) == std::cmp::Ordering::Less {
        exponent -= 1;
    }
    exponent
}

fn fixed_digits(digits: &str, places: usize, point: bool) -> String {
    if places == 0 {
        return format!("{digits}{}", if point { "." } else { "" });
    }
    let padded = format!("{:0>width$}", digits, width = places + 1);
    let split = padded.len() - places;
    format!("{}.{}", &padded[..split], &padded[split..])
}

fn exponent_suffix(exponent: i32, marker: char, minimum: usize) -> String {
    format!("{}{}{:0width$}", marker, if exponent < 0 { "-" } else { "+" }, exponent.abs(), width = minimum)
}

fn significant(coefficient: &BigUint, exponent: i32, sign: i32, precision: usize, mode: FormatRounding) -> (String, i32) {
    let mut exp = decimal_exponent(coefficient, exponent);
    let mut digits = digits_of(&scaled(coefficient, exponent, sign, precision as i32 - 1 - exp, mode));
    if digits.len() > precision {
        exp += 1;
        digits.truncate(precision);
    }
    while digits.len() < precision {
        digits.push('0');
    }
    (digits, exp)
}

fn hex(coefficient: &BigUint, exponent: i32, denormal: bool, sign: i32, precision: Option<usize>, alternate: bool, mode: FormatRounding, windows: bool, extended: bool) -> String {
    let fraction_bits: i32 = if extended { 63 } else { 52 };
    let mut exponent = if coefficient.is_zero() {
        0
    } else if denormal {
        if extended { -16382 } else { -1022 }
    } else {
        exponent + fraction_bits
    };
    let leading_bits = if extended && !windows { 4 } else { 1 };
    if !coefficient.is_zero() {
        exponent -= leading_bits - 1;
    }
    let fraction = fraction_bits - leading_bits + 1;
    let natural = ((fraction + 3) / 4) as usize;
    let places = precision.unwrap_or(if windows { 13 } else { natural });
    let shift = places as i32 * 4 - fraction;
    let scaled = if shift >= 0 {
        coefficient.shl(shift as usize)
    } else {
        quotient(coefficient, &BigUint::from_u64(1).shl(-shift as usize), sign, mode)
    };
    let digits = format!("{:x}", 0u64) + &format!("{:x}", scaled.low_u64());
    // Pad to places + 1 hex digits.
    let hex_digits = {
        let mut value = scaled.clone();
        let mut out = Vec::new();
        if value.is_zero() {
            out.push('0');
        } else {
            while !value.is_zero() {
                let (quotient, remainder) = value.div_rem(&BigUint::from_u64(16));
                out.push("0123456789abcdef".as_bytes()[remainder.low_u64() as usize] as char);
                value = quotient;
            }
            out.reverse();
        }
        out.into_iter().collect::<String>()
    };
    let mut digits = format!("{:0>width$}", hex_digits, width = places + 1);
    if digits.len() > places + 1 {
        digits = format!("1{:0>width$}", "", width = places);
        exponent += 4;
    }
    let split = digits.len() - places;
    let head = digits[..split].to_string();
    let tail = digits[split..].to_string();
    let fraction_text = if precision.is_none() && !windows {
        tail.trim_end_matches('0').to_string()
    } else {
        tail
    };
    if !fraction_text.is_empty() || alternate {
        format!("0x{head}.{fraction_text}{}", exponent_suffix(exponent, 'p', 1))
    } else {
        format!("0x{head}{}", exponent_suffix(exponent, 'p', 1))
    }
}

/// Decimal conversion rounds the guest binary value itself.
pub fn format_float(
    value: &BinaryValue,
    conversion: &str,
    precision: Option<usize>,
    alternate: bool,
    mode: FormatRounding,
    windows: bool,
    extended: bool,
    exponent_digits: usize,
) -> Result<String, String> {
    let lower = conversion.to_lowercase();
    let upper = conversion != lower;
    let text = match value {
        BinaryValue::Infinity { .. } => "inf".to_string(),
        BinaryValue::Unsupported { .. } => {
            if windows { "nan(ind)" } else { "nan" }.to_string()
        }
        BinaryValue::Nan { sign, payload, signaling } => {
            if windows && *signaling {
                "nan(snan)"
            } else if windows
                && *sign == 1
                && payload.word_count() == 2
                && payload.bit(62)
                && payload.bit_length() == 63
            {
                "nan(ind)"
            } else {
                "nan"
            }
            .to_string()
        }
        BinaryValue::Finite { sign, coefficient, exponent, denormal } => {
            let sign_value = match sign {
                0 => 0,
                _ => 1,
            };
            if lower == "a" {
                hex(
                    coefficient,
                    *exponent,
                    *denormal,
                    sign_value,
                    precision,
                    alternate,
                    mode,
                    windows,
                    extended,
                )
            } else if lower == "f" {
                let places = precision.unwrap_or(6);
                fixed_digits(
                    &digits_of(&scaled(coefficient, *exponent, sign_value, places as i32, mode)),
                    places,
                    alternate,
                )
            } else {
                let places = precision.unwrap_or(6);
                let count = if lower == "e" { places + 1 } else { places.max(1) };
                let (digits, exponent) = significant(
                    coefficient,
                    *exponent,
                    sign_value,
                    count,
                    mode,
                );
                if lower == "e" || exponent < -4 || exponent >= count as i32 {
                    let mut tail = digits[1..].to_string();
                    if lower == "g" && !alternate {
                        tail = tail.trim_end_matches('0').to_string();
                    }
                    let marker_char = if lower == "e" { 'e' } else { 'e' };
                    let suffix = exponent_suffix(exponent, marker_char, exponent_digits);
                    if tail.is_empty() && !alternate {
                        format!("{}{suffix}", &digits[..1])
                    } else if tail.is_empty() {
                        format!("{}{suffix}", &digits[..1])
                    } else {
                        format!("{}.{tail}{suffix}", &digits[..1])
                    }
                } else {
                    let decimal_places = (count as i32 - 1 - exponent) as usize;
                    let mut text = fixed_digits(&digits, decimal_places, alternate);
                    if !alternate && text.contains('.') {
                        while text.ends_with('0') {
                            text.pop();
                        }
                        if text.ends_with('.') {
                            text.pop();
                        }
                    }
                    text
                }
            }
        }
    };
    if upper {
        Ok(text.to_uppercase())
    } else {
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    

    fn value(coefficient: u64, exponent: i32) -> BinaryValue {
        BinaryValue::Finite {
            sign: 0,
            coefficient: BigUint::from_u64(coefficient),
            exponent,
            denormal: false,
        }
    }

    #[test]
    fn formats_fixed() {
        // 1.5 = 3 * 2^-1
        let result = format_float(
            &value(3, -1),
            "f",
            Some(1),
            false,
            FormatRounding::Nearest,
            false,
            false,
            2,
        )
        .unwrap();
        assert_eq!(result, "1.5");
    }

    #[test]
    fn formats_scientific() {
        let result = format_float(
            &value(3, -1),
            "E",
            Some(1),
            false,
            FormatRounding::Nearest,
            false,
            false,
            2,
        )
        .unwrap();
        assert_eq!(result, "1.5E+00");
    }
}
