// SPDX-License-Identifier: GPL-2.0-or-later
//! x87 extended operations (FSCALE, FPREM/FPREM1, F2XM1, FYL2X/FYL2XP1,
//! FXTRACT, FSINCOS, FPTAN). Port of `src/guest/floating-point/x87-extended.ts`.

use quake_foundation::biguint::BigUint;

use crate::floating::{
    arithmetic, convert_binary, from_integer, indefinite, round_rational, zero, BinaryOperation,
    BinaryResult, BinaryValue, NanSelection, Rounding, Sign, BINARY80, FLAG_DENORMAL_OPERAND,
    FLAG_INVALID, FLAG_PRECISION, FLAG_ZERO_DIVIDE,
};
use crate::trigonometric::{x87_trigonometric, X87TrigonometricResult};

const BITS: usize = 320;
const GUARD: usize = 64;

fn scale() -> BigUint {
    BigUint::from_u64(1).shl(BITS)
}

fn bit_length(value: &BigUint) -> usize {
    value.bit_length()
}

fn top_exponent(value: &BinaryValue) -> i64 {
    match value {
        BinaryValue::Finite {
            coefficient,
            exponent,
            ..
        } => (bit_length(coefficient) as i64) - 1 + *exponent as i64,
        _ => 0,
    }
}

fn nan_operand(values: &[&BinaryValue]) -> bool {
    values
        .iter()
        .any(|v| matches!(v, BinaryValue::Nan { .. } | BinaryValue::Unsupported { .. }))
}

fn invalid_result() -> BinaryResult {
    BinaryResult {
        value: indefinite(),
        flags: FLAG_INVALID,
        rounded_up: false,
    }
}

fn denormal_flag(values: &[&BinaryValue]) -> u8 {
    values
        .iter()
        .any(|v| matches!(v, BinaryValue::Finite { denormal: true, .. })) as u8
        * FLAG_DENORMAL_OPERAND
}

fn signed_negate(sign: Sign) -> Sign {
    if sign == 0 {
        1
    } else {
        0
    }
}

fn xor_sign(a: Sign, b: Sign) -> Sign {
    if a == b {
        0
    } else {
        1
    }
}

/// ln 2 in `scale` units with guard bits, from 2 * atanh(1/3).
fn ln2() -> BigUint {
    let one = BigUint::from_u64(1).shl(BITS + GUARD);
    let mut power = one.div_rem(&BigUint::from_u64(3)).0;
    let mut sum = power.clone();
    let mut index = 1u64;
    while !power.is_zero() {
        power = power.div_rem(&BigUint::from_u64(9)).0;
        sum = sum.add(&power.div_rem(&BigUint::from_u64(2 * index + 1)).0);
        index += 1;
    }
    sum.mul(&BigUint::from_u64(2)).shr(GUARD)
}

/// FSCALE: ST(0) * 2^trunc(ST(1)).
pub fn x87_scale(value: &BinaryValue, exponent: &BinaryValue, mode: Rounding) -> BinaryResult {
    if nan_operand(&[value, exponent]) {
        return arithmetic(
            BinaryOperation::Add,
            value,
            exponent,
            BINARY80,
            mode,
            NanSelection::X87,
        );
    }
    let flags = denormal_flag(&[value, exponent]);
    if let BinaryValue::Infinity { sign } = exponent {
        if *sign == 0 {
            if matches!(value, BinaryValue::Finite { coefficient, .. } if coefficient.is_zero()) {
                return invalid_result();
            }
            return BinaryResult {
                value: if matches!(value, BinaryValue::Infinity { .. }) {
                    value.clone()
                } else {
                    BinaryValue::Infinity {
                        sign: value_sign(value),
                    }
                },
                flags,
                rounded_up: false,
            };
        }
        return if matches!(value, BinaryValue::Infinity { .. }) {
            invalid_result()
        } else {
            BinaryResult {
                value: zero(value_sign(value)),
                flags,
                rounded_up: false,
            }
        };
    }
    if !matches!(value, BinaryValue::Finite { .. })
        || !matches!(exponent, BinaryValue::Finite { .. })
    {
        return BinaryResult {
            value: value.clone(),
            flags,
            rounded_up: false,
        };
    }
    if value.is_zero() {
        return BinaryResult {
            value: value.clone(),
            flags,
            rounded_up: false,
        };
    }
    let (value_sign, value_coeff, value_exp) = match value {
        BinaryValue::Finite {
            sign,
            coefficient,
            exponent,
            ..
        } => (*sign, coefficient, *exponent),
        _ => unreachable!(),
    };
    let (exp_sign, exp_coeff, exp_exp) = match exponent {
        BinaryValue::Finite {
            sign,
            coefficient,
            exponent,
            ..
        } => (*sign, coefficient, *exponent),
        _ => unreachable!(),
    };
    let mut count: i64 = 0;
    if !exp_coeff.is_zero() {
        let magnitude = if exp_exp >= 0 {
            exp_coeff.shl((exp_exp as usize).min(64))
        } else {
            exp_coeff.shr((-exp_exp) as usize)
        };
        // Clamp to +-100000 without overflowing i64 (magnitude can be huge).
        let limit = BigUint::from_u64(100_000);
        let clamped = if magnitude.cmp_abs(&limit) == std::cmp::Ordering::Greater {
            100_000i64
        } else {
            magnitude.low_u64() as i64
        };
        count = if exp_sign == 1 { -clamped } else { clamped };
    }
    let result = convert_binary(
        &BinaryValue::Finite {
            sign: value_sign,
            coefficient: value_coeff.clone(),
            exponent: value_exp + count as i32,
            denormal: false,
        },
        BINARY80,
        mode,
    );
    BinaryResult {
        flags: result.flags | flags,
        ..result
    }
}

fn value_sign(value: &BinaryValue) -> Sign {
    match value {
        BinaryValue::Finite { sign, .. }
        | BinaryValue::Infinity { sign, .. }
        | BinaryValue::Nan { sign, .. }
        | BinaryValue::Unsupported { sign, .. } => *sign,
    }
}

/// FPREM (truncating) and FPREM1 (IEEE nearest-even).
pub struct X87RemainderResult {
    pub result: BinaryResult,
    pub complete: bool,
    pub quotient: i64,
}

pub fn x87_remainder(
    dividend: &BinaryValue,
    divisor: &BinaryValue,
    ieee: bool,
    mode: Rounding,
) -> X87RemainderResult {
    let done = |result: BinaryResult, quotient: i64| X87RemainderResult {
        result,
        complete: true,
        quotient,
    };
    if nan_operand(&[dividend, divisor]) {
        return done(
            arithmetic(
                BinaryOperation::Add,
                dividend,
                divisor,
                BINARY80,
                mode,
                NanSelection::X87,
            ),
            0,
        );
    }
    let flags = denormal_flag(&[dividend, divisor]);
    if matches!(dividend, BinaryValue::Infinity { .. })
        || matches!(divisor, BinaryValue::Finite { coefficient, .. } if coefficient.is_zero())
    {
        return done(invalid_result(), 0);
    }
    if matches!(divisor, BinaryValue::Infinity { .. })
        || !matches!(dividend, BinaryValue::Finite { .. })
        || !matches!(divisor, BinaryValue::Finite { .. })
        || dividend.is_zero()
    {
        return done(
            BinaryResult {
                value: dividend.clone(),
                flags,
                rounded_up: false,
            },
            0,
        );
    }
    let (dividend_sign, dividend_coeff, dividend_exp) = match dividend {
        BinaryValue::Finite {
            sign,
            coefficient,
            exponent,
            ..
        } => (*sign, coefficient, *exponent),
        _ => unreachable!(),
    };
    let (divisor_coeff, divisor_exp) = match divisor {
        BinaryValue::Finite {
            coefficient,
            exponent,
            ..
        } => (coefficient, *exponent),
        _ => unreachable!(),
    };
    let gap = top_exponent(dividend) - top_exponent(divisor);
    let partial = gap >= 64;
    let lowest = dividend_exp.min(divisor_exp);
    let a = dividend_coeff.shl((dividend_exp - lowest) as usize);
    let mut b = divisor_coeff.shl((divisor_exp - lowest) as usize);
    if partial {
        b = b.shl((gap - 32) as usize);
    }
    let (mut quotient, mut remainder) = a.div_rem(&b);
    // TS: remainder (unsigned) with an IEEE adjustment; `remainder -= b` goes
    // negative there, flipping the result sign.
    let mut adjusted = false;
    if ieee && !partial {
        let doubled = remainder.mul(&BigUint::from_u64(2));
        if doubled.cmp_abs(&b) == std::cmp::Ordering::Greater
            || (doubled.cmp_abs(&b) == std::cmp::Ordering::Equal && quotient.bit(0))
        {
            quotient = quotient.add(&BigUint::from_u64(1));
            remainder = b.sub(&remainder);
            adjusted = true;
        }
    }
    let sign = if adjusted {
        signed_negate(dividend_sign)
    } else {
        dividend_sign
    };
    let magnitude = remainder;
    let result = if magnitude.is_zero() {
        BinaryResult {
            value: zero(dividend_sign),
            flags: 0,
            rounded_up: false,
        }
    } else {
        convert_binary(
            &BinaryValue::Finite {
                sign,
                coefficient: magnitude,
                exponent: lowest,
                denormal: false,
            },
            BINARY80,
            mode,
        )
    };
    X87RemainderResult {
        result: BinaryResult {
            flags: result.flags | flags,
            ..result
        },
        complete: !partial,
        quotient: (quotient.low_u64() & 7) as i64,
    }
}

/// F2XM1: 2^x - 1.
pub fn x87_two_power_minus_one(value: &BinaryValue, mode: Rounding) -> BinaryResult {
    if matches!(
        value,
        BinaryValue::Nan { .. } | BinaryValue::Unsupported { .. }
    ) {
        return convert_binary(value, BINARY80, mode);
    }
    if let BinaryValue::Infinity { sign } = value {
        return if *sign == 0 {
            BinaryResult {
                value: value.clone(),
                flags: 0,
                rounded_up: false,
            }
        } else {
            BinaryResult {
                value: from_integer(-1),
                flags: 0,
                rounded_up: false,
            }
        };
    }
    let flags = FLAG_PRECISION | denormal_flag(&[value]);
    let (sign, coefficient, exponent) = match value {
        BinaryValue::Finite {
            sign,
            coefficient,
            exponent,
            ..
        } => (*sign, coefficient, *exponent),
        _ => unreachable!(),
    };
    if coefficient.is_zero() {
        return BinaryResult {
            value: value.clone(),
            flags: denormal_flag(&[value]),
            rounded_up: false,
        };
    }
    if top_exponent(value) < -300 {
        let result = round_rational(
            sign,
            &coefficient.mul(&ln2()),
            &scale(),
            exponent,
            BINARY80,
            mode,
        );
        return BinaryResult {
            flags: result.flags | flags,
            ..result
        };
    }
    let shift = exponent + BITS as i32;
    let fixed = if shift >= 0 {
        coefficient.shl(shift as usize)
    } else {
        coefficient.shr((-shift) as usize)
    };
    // y = ((sign ? -fixed : fixed) * ln2()) / scale, signed division truncating to zero.
    let y_mag = fixed.mul(&ln2()).div_rem(&scale()).0;
    let y_neg = sign == 1 && !y_mag.is_zero();
    // Signed-magnitude series: term = y; sum = y; term = term*y / (scale*i); sum += term.
    let (mut term_neg, mut term) = (y_neg, y_mag.clone());
    let (mut sum_neg, mut sum) = (y_neg, y_mag.clone());
    let scale_norm = scale();
    for index in 2u64.. {
        term = term
            .mul(&y_mag)
            .div_rem(&scale_norm.mul(&BigUint::from_u64(index)))
            .0;
        term_neg ^= y_neg;
        if term.is_zero() {
            break;
        }
        if term_neg == sum_neg {
            sum = sum.add(&term);
        } else {
            match sum.cmp_abs(&term) {
                std::cmp::Ordering::Greater => sum = sum.sub(&term),
                std::cmp::Ordering::Less => {
                    sum = term.sub(&sum);
                    sum_neg = term_neg;
                }
                std::cmp::Ordering::Equal => {
                    sum = BigUint::zero();
                    sum_neg = false;
                }
            }
        }
        if term.is_zero() {
            break;
        }
    }
    let signed = if sum.is_zero() { 0 } else { sum_neg as u8 };
    let result = convert_binary(
        &BinaryValue::Finite {
            sign: signed,
            coefficient: sum.clone(),
            exponent: -(BITS as i32),
            denormal: false,
        },
        BINARY80,
        mode,
    );
    BinaryResult {
        flags: result.flags | flags,
        ..result
    }
}

/// log2 of a positive finite coefficient * 2^exponent, in `scale` units (signed).
/// Returns (negative, magnitude).
fn log2_fixed(coefficient: &BigUint, exponent: i64) -> (bool, BigUint) {
    let length = bit_length(coefficient);
    let e = (length as i64) - 1 + exponent;
    let mantissa = if (length as i64) > BITS as i64 {
        coefficient.shr(length - 1 - BITS)
    } else {
        coefficient.shl(BITS - (length - 1))
    };
    let scale = scale();
    // z = ((mantissa - scale) * scale) / (mantissa + scale); mantissa >= scale.
    let difference = mantissa.sub(&scale);
    let denom = mantissa.add(&scale);
    let z = difference.mul(&scale).div_rem(&denom).0;
    let squared = z.mul(&z).div_rem(&scale).0;
    let (mut power, mut sum) = (z.clone(), z.clone());
    let mut index = 1u64;
    while !power.is_zero() {
        power = power.mul(&squared).div_rem(&scale).0;
        let addend = power.div_rem(&BigUint::from_u64(2 * index + 1)).0;
        if addend.is_zero() {
            break;
        }
        sum = sum.add(&addend);
        index += 1;
    }
    // 2 * sum * scale / ln2() is the fractional part in [0, scale).
    let frac = sum.mul(&BigUint::from_u64(2)).mul(&scale).div_rem(&ln2()).0;
    if e >= 0 {
        (false, BigUint::from_u64(e as u64).mul(&scale).add(&frac))
    } else {
        let whole = BigUint::from_u64(e.unsigned_abs()).mul(&scale);
        match whole.cmp_abs(&frac) {
            std::cmp::Ordering::Greater => (true, whole.sub(&frac)),
            std::cmp::Ordering::Less => (false, frac.sub(&whole)),
            std::cmp::Ordering::Equal => (false, BigUint::zero()),
        }
    }
}

fn log_times(y: &BinaryValue, x: &BinaryValue, plus_one: bool, mode: Rounding) -> BinaryResult {
    if nan_operand(&[y, x]) {
        return arithmetic(
            BinaryOperation::Add,
            y,
            x,
            BINARY80,
            mode,
            NanSelection::X87,
        );
    }
    let flags = denormal_flag(&[y, x]);
    let infinite = |sign: Sign| BinaryResult {
        value: BinaryValue::Infinity { sign },
        flags,
        rounded_up: false,
    };
    let y_zero = matches!(y, BinaryValue::Finite { coefficient, .. } if coefficient.is_zero());
    // The argument of the logarithm is x (FYL2X) or 1 + x (FYL2XP1).
    if let BinaryValue::Infinity { sign } = x {
        if *sign == 1 {
            return invalid_result();
        }
        return if y_zero {
            invalid_result()
        } else {
            infinite(value_sign(y))
        };
    }
    if !matches!(x, BinaryValue::Finite { .. }) {
        return invalid_result();
    }
    let (mut coefficient, mut exponent, sign) = match x {
        BinaryValue::Finite {
            sign,
            coefficient,
            exponent,
            ..
        } => (coefficient.clone(), *exponent, *sign),
        _ => unreachable!(),
    };
    if plus_one {
        if coefficient.is_zero() {
            return if matches!(y, BinaryValue::Finite { .. }) {
                BinaryResult {
                    value: zero(xor_sign(value_sign(y), sign)),
                    flags,
                    rounded_up: false,
                }
            } else {
                invalid_result()
            };
        }
        if top_exponent(x) < -200 {
            if matches!(y, BinaryValue::Infinity { .. }) {
                return infinite(xor_sign(value_sign(y), sign));
            }
            if !matches!(y, BinaryValue::Finite { .. }) {
                return invalid_result();
            }
            let reciprocal = scale().shl(GUARD).div_rem(&ln2()).0;
            let (y_sign, y_coeff, y_exp) = match y {
                BinaryValue::Finite {
                    sign,
                    coefficient,
                    exponent,
                    ..
                } => (*sign, coefficient, *exponent),
                _ => unreachable!(),
            };
            let result = round_rational(
                xor_sign(y_sign, sign),
                &y_coeff.mul(&coefficient).mul(&reciprocal),
                &BigUint::from_u64(1).shl(GUARD),
                y_exp + exponent,
                BINARY80,
                mode,
            );
            return BinaryResult {
                flags: result.flags | flags | FLAG_PRECISION,
                ..result
            };
        }
        let shift: i32 = if exponent < 0 { -exponent } else { 0 };
        let one = BigUint::from_u64(1).shl(shift as usize);
        let aligned = if exponent >= 0 {
            coefficient.shl(exponent as usize)
        } else {
            coefficient.clone()
        };
        // TS: total = one - aligned (signed); total <= 0 with total < 0 is invalid.
        if sign == 1 && aligned.cmp_abs(&one) == std::cmp::Ordering::Greater {
            return invalid_result();
        }
        let total = if sign == 1 {
            one.sub(&aligned)
        } else {
            one.add(&aligned)
        };
        if total.is_zero() {
            return if y_zero {
                invalid_result()
            } else {
                infinite(signed_negate(value_sign(y)))
            };
        }
        coefficient = total;
        exponent = -shift;
        // TS sets `sign = 0` here; it is never read again on this path.
    } else if coefficient.is_zero() {
        return if y_zero {
            invalid_result()
        } else {
            BinaryResult {
                value: BinaryValue::Infinity {
                    sign: signed_negate(value_sign(y)),
                },
                flags: flags | FLAG_ZERO_DIVIDE,
                rounded_up: false,
            }
        };
    } else if sign == 1 {
        return invalid_result();
    }
    let length = bit_length(&coefficient);
    let argument_is_one =
        coefficient == BigUint::from_u64(1).shl(length - 1) && exponent == -((length as i32) - 1);
    if matches!(y, BinaryValue::Infinity { .. }) {
        return if argument_is_one {
            invalid_result()
        } else {
            infinite(xor_sign(
                if exponent as i64 + length as i64 - 1 < 0 {
                    1
                } else {
                    0
                },
                value_sign(y),
            ))
        };
    }
    if !matches!(y, BinaryValue::Finite { .. }) {
        return invalid_result();
    }
    if y_zero {
        return BinaryResult {
            value: zero(value_sign(y)),
            flags,
            rounded_up: false,
        };
    }
    let (negative, logarithm) = log2_fixed(&coefficient, exponent as i64);
    if logarithm.is_zero() {
        return BinaryResult {
            value: zero(value_sign(y)),
            flags,
            rounded_up: false,
        };
    }
    let (y_sign, y_coeff, y_exp) = match y {
        BinaryValue::Finite {
            sign,
            coefficient,
            exponent,
            ..
        } => (*sign, coefficient, *exponent),
        _ => unreachable!(),
    };
    let result = round_rational(
        xor_sign(y_sign, if negative { 1 } else { 0 }),
        &y_coeff.mul(&logarithm),
        &scale(),
        y_exp,
        BINARY80,
        mode,
    );
    let exact = argument_is_one || (logarithm.div_rem(&scale()).1.is_zero() && result.flags == 0);
    BinaryResult {
        flags: result.flags | flags | if exact { 0 } else { FLAG_PRECISION },
        ..result
    }
}

/// FYL2X: ST(1) * log2(ST(0)).
pub fn x87_log2(y: &BinaryValue, x: &BinaryValue, mode: Rounding) -> BinaryResult {
    log_times(y, x, false, mode)
}

/// FYL2XP1: ST(1) * log2(ST(0) + 1).
pub fn x87_log2_plus_one(y: &BinaryValue, x: &BinaryValue, mode: Rounding) -> BinaryResult {
    log_times(y, x, true, mode)
}

pub struct X87ExtractResult {
    pub exponent: BinaryValue,
    pub significand: BinaryValue,
    pub flags: u8,
}

/// FXTRACT: unbiased exponent and significand in [1, 2).
pub fn x87_extract(value: &BinaryValue) -> X87ExtractResult {
    if matches!(
        value,
        BinaryValue::Nan { .. } | BinaryValue::Unsupported { .. }
    ) {
        let flags = if matches!(
            value,
            BinaryValue::Nan {
                signaling: false,
                ..
            }
        ) {
            0
        } else {
            FLAG_INVALID
        };
        return X87ExtractResult {
            exponent: value.clone(),
            significand: value.clone(),
            flags,
        };
    }
    if let BinaryValue::Infinity { .. } = value {
        return X87ExtractResult {
            exponent: BinaryValue::Infinity { sign: 0 },
            significand: value.clone(),
            flags: 0,
        };
    }
    if value.is_zero() {
        return X87ExtractResult {
            exponent: BinaryValue::Infinity { sign: 1 },
            significand: value.clone(),
            flags: FLAG_ZERO_DIVIDE,
        };
    }
    let (sign, coefficient, _exponent) = match value {
        BinaryValue::Finite {
            sign,
            coefficient,
            exponent,
            ..
        } => (*sign, coefficient, *exponent),
        _ => unreachable!(),
    };
    let length = bit_length(coefficient);
    X87ExtractResult {
        exponent: from_integer(top_exponent(value) as i128),
        significand: BinaryValue::Finite {
            sign,
            coefficient: coefficient.clone(),
            exponent: -((length as i32) - 1),
            denormal: false,
        },
        flags: denormal_flag(&[value]),
    }
}

pub struct X87SineCosineResult {
    pub sine: BinaryResult,
    pub cosine: BinaryResult,
}

/// FSINCOS: both sine and cosine of one operand; null when beyond 2^63.
pub fn x87_sine_cosine(value: &BinaryValue, mode: Rounding) -> Option<X87SineCosineResult> {
    let sine = x87_trigonometric(value, false, mode);
    let cosine = x87_trigonometric(value, true, mode);
    match (sine, cosine) {
        (X87TrigonometricResult::Result(sine), X87TrigonometricResult::Result(cosine)) => {
            Some(X87SineCosineResult { sine, cosine })
        }
        _ => None,
    }
}

/// FPTAN: sin/cos as one operation; null when beyond 2^63.
pub fn x87_tangent(value: &BinaryValue, mode: Rounding) -> Option<BinaryResult> {
    let pair = x87_sine_cosine(value, mode)?;
    let quotient = arithmetic(
        BinaryOperation::Divide,
        &pair.sine.value,
        &pair.cosine.value,
        BINARY80,
        mode,
        NanSelection::X87,
    );
    Some(BinaryResult {
        flags: quotient.flags | pair.sine.flags | pair.cosine.flags,
        ..quotient
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::floating::{decode_binary, read_bits};

    fn unhex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    fn big_decimal(text: &str) -> BigUint {
        // Oracle emits decimal strings (BigInt.toString()); parse digit by digit.
        let mut value = BigUint::zero();
        for digit in text.bytes() {
            let nibble = (digit as char).to_digit(10).unwrap() as u64;
            value = value
                .mul(&BigUint::from_u64(10))
                .add(&BigUint::from_u64(nibble));
        }
        value
    }

    fn pool(name: &str) -> BinaryValue {
        match name {
            "one" => decode_binary(&read_bits(&unhex("0000000000000080FF3F")), 80),
            "two" => decode_binary(&read_bits(&unhex("00000000000000800040")), 80),
            "ten" => decode_binary(&read_bits(&unhex("00000000000000A00240")), 80),
            "half" => decode_binary(&read_bits(&unhex("0000000000000080FE3F")), 80),
            "oneHalf" => decode_binary(&read_bits(&unhex("00000000000000C0FF3F")), 80),
            "threeQuarters" => decode_binary(&read_bits(&unhex("00000000000000C0FE3F")), 80),
            "three" => decode_binary(&read_bits(&unhex("00000000000000C00040")), 80),
            "four" => decode_binary(&read_bits(&unhex("00000000000000800140")), 80),
            "negOne" => decode_binary(&read_bits(&unhex("0000000000000080FFBF")), 80),
            "negTwo" => decode_binary(&read_bits(&unhex("000000000000008000C0")), 80),
            "negThree" => decode_binary(&read_bits(&unhex("00000000000000C000C0")), 80),
            "negHalf" => decode_binary(&read_bits(&unhex("0000000000000080FEBF")), 80),
            "denormalMin" => decode_binary(&read_bits(&unhex("01000000000000000000")), 80),
            "zeroPos" => decode_binary(&read_bits(&unhex("00000000000000000000")), 80),
            "zeroNeg" => decode_binary(&read_bits(&unhex("00000000000000000080")), 80),
            "infPos" => decode_binary(&read_bits(&unhex("0000000000000080FF7F")), 80),
            "infNeg" => decode_binary(&read_bits(&unhex("0000000000000080FFFF")), 80),
            other => panic!("unknown pool name {other}"),
        }
    }

    include!("x87_extended_goldens.rs");

    #[test]
    fn scale_matches_oracle() {
        for (v, e, want) in scale_cases() {
            assert_eq!(
                x87_scale(&pool(v), &pool(e), Rounding::Nearest),
                want,
                "scale {v} by {e}"
            );
        }
    }

    #[test]
    fn remainder_matches_oracle() {
        for (a, b, ieee, want, complete, quotient) in remainder_cases() {
            let got = x87_remainder(&pool(a), &pool(b), ieee, Rounding::Nearest);
            assert_eq!(got.result, want, "remainder {a} % {b} ieee={ieee}");
            assert_eq!(got.complete, complete, "remainder {a} % {b} complete");
            assert_eq!(got.quotient, quotient, "remainder {a} % {b} quotient");
        }
    }

    #[test]
    fn two_power_minus_one_matches_oracle() {
        for (v, want) in f2xm1_cases() {
            assert_eq!(
                x87_two_power_minus_one(&pool(v), Rounding::Nearest),
                want,
                "f2xm1 {v}"
            );
        }
    }

    #[test]
    fn log2_matches_oracle() {
        for (y, x, want) in log2_cases() {
            assert_eq!(
                x87_log2(&pool(y), &pool(x), Rounding::Nearest),
                want,
                "log2 {y} * log2({x})"
            );
        }
    }

    #[test]
    fn log2_plus_one_matches_oracle() {
        for (y, x, want) in log2p1_cases() {
            assert_eq!(
                x87_log2_plus_one(&pool(y), &pool(x), Rounding::Nearest),
                want,
                "log2p1 {y} * log2(1+{x})"
            );
        }
    }

    #[test]
    fn extract_matches_oracle() {
        for (v, exponent, significand, flags) in extract_cases() {
            let got = x87_extract(&pool(v));
            assert_eq!(got.exponent, exponent, "extract {v} exponent");
            assert_eq!(got.significand, significand, "extract {v} significand");
            assert_eq!(got.flags, flags, "extract {v} flags");
        }
    }

    #[test]
    fn sine_cosine_matches_oracle() {
        for (v, want) in sincos_cases() {
            match (x87_sine_cosine(&pool(v), Rounding::Nearest), want) {
                (None, None) => {}
                (Some(pair), Some((sine, cosine))) => {
                    assert_eq!(pair.sine, sine, "sincos {v} sine");
                    assert_eq!(pair.cosine, cosine, "sincos {v} cosine");
                }
                (None, Some(_)) => panic!("sincos {v}: oracle has pair, Rust None"),
                (Some(_), None) => panic!("sincos {v}: oracle None, Rust has pair"),
            }
        }
    }

    #[test]
    fn tangent_matches_oracle() {
        for (v, want) in tangent_cases() {
            assert_eq!(
                x87_tangent(&pool(v), Rounding::Nearest),
                want,
                "tangent {v}"
            );
        }
    }
}
