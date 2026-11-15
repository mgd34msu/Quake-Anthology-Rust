// SPDX-License-Identifier: GPL-2.0-or-later
//! x87 trigonometric functions (FSIN/FCOS/FPTAN/FPATAN family).
//! Port of `src/guest/floating-point/trigonometric.ts`.

use quake_foundation::biguint::BigUint;

use crate::floating::{
    arithmetic, convert_binary, from_integer, indefinite, round_rational, zero, BinaryOperation,
    BinaryResult, BinaryValue, Rounding, BINARY80, FLAG_DENORMAL_OPERAND, FLAG_INVALID,
    FLAG_PRECISION,
};

const FRACTION_BITS: usize = 256;

fn pi() -> BigUint {
    BigUint::from_hex("3243f6a8885a308d313198a2e03707344a4093822299f31d0082efa98ec4e6c89")
}

fn scale() -> BigUint {
    BigUint::from_u64(1).shl(FRACTION_BITS)
}

/// (negative, magnitude) subtraction: `(a_sign, a) - (b_sign, b)`.
/// Mirrors signed `BigInt` arithmetic in TS (division-free here).
fn signed_sub(a_sign: bool, a: &BigUint, b_sign: bool, b: &BigUint) -> (bool, BigUint) {
    let b_sign = !b_sign;
    if a_sign == b_sign {
        (a_sign, a.add(b))
    } else {
        match a.cmp_abs(b) {
            std::cmp::Ordering::Greater => (a_sign, a.sub(b)),
            std::cmp::Ordering::Less => (b_sign, b.sub(a)),
            std::cmp::Ordering::Equal => (false, BigUint::zero()),
        }
    }
}

/// Result of `x87Trigonometric` (FSIN/FCOS).
#[derive(Debug, Clone, PartialEq)]
pub enum X87TrigonometricResult {
    OutOfRange,
    Result(BinaryResult),
}

/// `x87Trigonometric`: sin if `!cosine`, cos if `cosine`.
pub fn x87_trigonometric(
    value: &BinaryValue,
    cosine: bool,
    mode: Rounding,
) -> X87TrigonometricResult {
    if matches!(value, BinaryValue::Infinity { .. }) {
        return X87TrigonometricResult::Result(BinaryResult {
            value: indefinite(),
            flags: FLAG_INVALID,
            rounded_up: false,
        });
    }
    if !matches!(value, BinaryValue::Finite { .. }) {
        return X87TrigonometricResult::Result(convert_binary(value, BINARY80, mode));
    }
    if value.is_zero() {
        return X87TrigonometricResult::Result(BinaryResult {
            value: if cosine {
                from_integer(1)
            } else {
                value.clone()
            },
            flags: 0,
            rounded_up: false,
        });
    }
    let (coefficient, exponent, sign, denormal) = match value {
        BinaryValue::Finite {
            coefficient,
            exponent,
            sign,
            denormal,
        } => (coefficient, *exponent, *sign, *denormal),
        _ => unreachable!(),
    };
    let exponent_of = coefficient.bit_length() as i64 - 1 + exponent as i64;
    if exponent_of >= 63 {
        return X87TrigonometricResult::OutOfRange;
    }
    let flags = FLAG_PRECISION | if denormal { FLAG_DENORMAL_OPERAND } else { 0 };
    let pi = pi();
    let scale = scale();
    let source_pi = pi.shr(190);
    let source_pi_scaled = source_pi.shl(190);
    if exponent_of <= -128 {
        let approximation: BinaryValue = if cosine {
            BinaryValue::Finite {
                sign: 0,
                coefficient: scale.sub(&BigUint::from_u64(1)),
                exponent: -(FRACTION_BITS as i32),
                denormal: false,
            }
        } else {
            BinaryValue::Finite {
                sign,
                coefficient: coefficient.mul(&pi).shl(128).div_rem(&source_pi).0,
                exponent: exponent - 318,
                denormal: false,
            }
        };
        let result = convert_binary(&approximation, BINARY80, mode);
        return X87TrigonometricResult::Result(BinaryResult {
            flags: result.flags | flags,
            ..result
        });
    }
    let shift = exponent + FRACTION_BITS as i32;
    let scaled = if shift >= 0 {
        coefficient.shl(shift as usize)
    } else {
        coefficient.shr((-shift) as usize)
    };
    let modulus = source_pi_scaled.shl(1);
    let remainder = scaled.div_rem(&modulus).1;
    // TS folds the remainder into (-pi, pi] as a signed BigInt: values above
    // sourcePiScaled wrap to negative; the operand sign then negates it.
    let (angle_negative, angle_mag) = match remainder.cmp_abs(&source_pi_scaled) {
        std::cmp::Ordering::Greater => (1u8, modulus.sub(&remainder)),
        _ => (0u8, remainder),
    };
    let angle_negative = angle_negative ^ if sign == 1 { 1 } else { 0 };
    let folded = angle_mag.mul(&pi).div_rem(&source_pi_scaled).0;
    let squared = folded.mul(&folded);
    // Series terms: (sign, magnitude); strictly alternating, dividing once.
    // The sine series starts from the signed angle; cosine from +scale.
    let (mut term_sign, mut term) = (
        if cosine { 0u8 } else { angle_negative },
        if cosine {
            scale.clone()
        } else {
            folded.clone()
        },
    );
    let (mut sum_sign, mut sum) = (term_sign, term.clone());
    let scale_squared = scale.mul(&scale);
    for index in 1u64.. {
        let denominator = if cosine {
            (2 * index - 1) * (2 * index)
        } else {
            (2 * index) * (2 * index + 1)
        };
        term = term
            .mul(&squared)
            .div_rem(&scale_squared.mul(&BigUint::from_u64(denominator)))
            .0;
        term_sign ^= 1;
        if term.is_zero() {
            break;
        }
        if term_sign == sum_sign {
            sum = sum.add(&term);
        } else {
            match sum.cmp_abs(&term) {
                std::cmp::Ordering::Less => {
                    sum = term.sub(&sum);
                    sum_sign = term_sign;
                }
                std::cmp::Ordering::Equal => {
                    sum = BigUint::zero();
                }
                std::cmp::Ordering::Greater => {
                    sum = sum.sub(&term);
                }
            }
        }
    }
    // TS: `sign: sum < 0n ? 1 : 0`; a zero sum is never negative.
    let signed = if sum.is_zero() { 0 } else { sum_sign };
    let result = convert_binary(
        &BinaryValue::Finite {
            sign: signed,
            coefficient: sum.clone(),
            exponent: -(FRACTION_BITS as i32),
            denormal: false,
        },
        BINARY80,
        mode,
    );
    X87TrigonometricResult::Result(BinaryResult {
        flags: result.flags | flags,
        ..result
    })
}

/// `x87Arctangent` (FPATAN over Cartesian (y, x)).
pub fn x87_arctangent(y: &BinaryValue, x: &BinaryValue, mode: Rounding) -> BinaryResult {
    let bad = |_y: &BinaryValue, _x: &BinaryValue| -> bool {
        matches!(
            _y,
            BinaryValue::Nan { .. } | BinaryValue::Unsupported { .. }
        ) || matches!(
            _x,
            BinaryValue::Nan { .. } | BinaryValue::Unsupported { .. }
        )
    };
    if bad(y, x) {
        return arithmetic(
            BinaryOperation::Add,
            y,
            x,
            BINARY80,
            mode,
            crate::floating::NanSelection::X87,
        );
    }
    let y_finite = matches!(y, BinaryValue::Finite { .. });
    let x_finite = matches!(x, BinaryValue::Finite { .. });
    let source_flags = (matches!(y, BinaryValue::Finite { denormal: true, .. })
        || matches!(x, BinaryValue::Finite { denormal: true, .. })) as u8
        * FLAG_DENORMAL_OPERAND;
    let pi = pi();
    let scale = scale();
    let angle_result = |angle: &BigUint, y_sign: u8| -> BinaryResult {
        let result = round_rational(y_sign, angle, &scale, 0, BINARY80, mode);
        BinaryResult {
            flags: result.flags | source_flags | if angle.is_zero() { 0 } else { FLAG_PRECISION },
            ..result
        }
    };
    let y_sign = match y {
        BinaryValue::Finite { sign, .. } | BinaryValue::Infinity { sign, .. } => *sign,
        _ => 0,
    };
    let x_sign = match x {
        BinaryValue::Finite { sign, .. } | BinaryValue::Infinity { sign, .. } => *sign,
        _ => 0,
    };
    if y_finite && y.is_zero() {
        if x_sign == 1 {
            return angle_result(&pi, y_sign);
        }
        return BinaryResult {
            value: zero(y_sign),
            flags: source_flags,
            rounded_up: false,
        };
    }
    if matches!(y, BinaryValue::Infinity { .. }) {
        // (pi, sign): infinity/infinity picks a quadrant; finite x means pi/2.
        let angle = if !x_finite {
            if x_sign == 1 {
                pi.mul(&BigUint::from_u64(3))
                    .div_rem(&BigUint::from_u64(4))
                    .0
            } else {
                pi.div_rem(&BigUint::from_u64(4)).0
            }
        } else {
            pi.div_rem(&BigUint::from_u64(2)).0
        };
        return angle_result(&angle, y_sign);
    }
    if !x_finite {
        let zero = BigUint::zero();
        return angle_result(if x_sign == 1 { &pi } else { &zero }, y_sign);
    }
    let (y_coeff, y_exp) = match y {
        BinaryValue::Finite {
            coefficient,
            exponent,
            ..
        } => (coefficient, *exponent),
        _ => unreachable!(),
    };
    let (x_coeff, x_exp) = match x {
        BinaryValue::Finite {
            coefficient,
            exponent,
            ..
        } => (coefficient, *exponent),
        _ => unreachable!(),
    };
    if x_coeff.is_zero() {
        return angle_result(&pi.div_rem(&BigUint::from_u64(2)).0, y_sign);
    }
    let shift = y_exp - x_exp;
    let numerator = if shift >= 0 {
        y_coeff.shl(shift as usize)
    } else {
        y_coeff.clone()
    };
    let denominator = if shift >= 0 {
        x_coeff.clone()
    } else {
        x_coeff.shl((-shift) as usize)
    };
    if x_sign == 0 && numerator.shl(128).cmp_abs(&denominator) != std::cmp::Ordering::Greater {
        let result = round_rational(
            y_sign,
            &numerator.mul(&BigUint::from_u64(1).shl(256).sub(&BigUint::from_u64(1))),
            &denominator.mul(&scale),
            0,
            BINARY80,
            mode,
        );
        return BinaryResult {
            flags: result.flags | source_flags | FLAG_PRECISION,
            ..result
        };
    }
    let reciprocal = numerator.cmp_abs(&denominator) == std::cmp::Ordering::Greater;
    let z_mag = if reciprocal {
        denominator.mul(&scale).div_rem(&numerator).0
    } else {
        numerator.mul(&scale).div_rem(&denominator).0
    };
    // Signed (negative, magnitude) pairs: after the reduction `z - scale` goes
    // negative in TS, and the series then runs on a negative z.
    let reduced = z_mag.cmp_abs(&BigUint::from_u64(1).shl(255)) == std::cmp::Ordering::Greater;
    let (z_neg, z) = if reduced {
        // ((z - scale) * scale) / (z + scale), z <= scale here.
        let mag = scale.sub(&z_mag).mul(&scale).div_rem(&z_mag.add(&scale)).0;
        (z_mag != scale, mag)
    } else {
        (false, z_mag)
    };
    let squared = z.mul(&z);
    let scale_squared = scale.mul(&scale);
    let (mut power_neg, mut power) = (z_neg, z.clone());
    let (mut angle_neg, mut angle) = (z_neg, z.clone());
    for index in 1u64.. {
        power = power.mul(&squared).div_rem(&scale_squared).0;
        power_neg = !power_neg;
        if power.is_zero() {
            break;
        }
        let addend = power.div_rem(&BigUint::from_u64(2 * index + 1)).0;
        if addend.is_zero() {
            break;
        }
        // angle += (power_neg, addend)
        let (neg, mag) = signed_sub(angle_neg, &angle, !power_neg, &addend);
        angle_neg = neg;
        angle = mag;
    }
    let quarter_pi = pi.div_rem(&BigUint::from_u64(4)).0;
    let half_pi = pi.div_rem(&BigUint::from_u64(2)).0;
    if reduced {
        let (neg, mag) = signed_sub(angle_neg, &angle, true, &quarter_pi);
        angle_neg = neg;
        angle = mag;
    }
    if reciprocal {
        // angle = pi/2 - angle
        let (neg, mag) = signed_sub(false, &half_pi, angle_neg, &angle);
        angle_neg = neg;
        angle = mag;
    }
    if x_sign == 1 {
        // angle = pi - angle
        let (neg, mag) = signed_sub(false, &pi, angle_neg, &angle);
        angle_neg = neg;
        angle = mag;
    }
    debug_assert!(!angle_neg || angle.is_zero(), "arctan angle must be >= 0");
    if angle_neg {
        // TS never produces this; keep a defined value rather than underflow.
        angle = BigUint::zero();
        angle_neg = false;
    }
    let _ = angle_neg;
    angle_result(&angle, y_sign)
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

    fn big_hex(text: &str) -> BigUint {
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
            "negOne" => decode_binary(&read_bits(&unhex("0000000000000080FFBF")), 80),
            "denormalMin" => decode_binary(&read_bits(&unhex("01000000000000000000")), 80),
            "oneHalf" => decode_binary(&read_bits(&unhex("00000000000000C0FF3F")), 80),
            "threeQuarters" => decode_binary(&read_bits(&unhex("00000000000000C0FE3F")), 80),
            "three" => decode_binary(&read_bits(&unhex("00000000000000C00040")), 80),
            "four" => decode_binary(&read_bits(&unhex("00000000000000800140")), 80),
            "zeroPos" => decode_binary(&read_bits(&unhex("00000000000000000000")), 80),
            "zeroNeg" => decode_binary(&read_bits(&unhex("00000000000000000080")), 80),
            "infPos" => decode_binary(&read_bits(&unhex("0000000000000080FF7F")), 80),
            other => panic!("unknown pool name {other}"),
        }
    }

    include!("trigonometric_goldens.rs");

    #[test]
    fn trigonometric_matches_oracle() {
        for (name, cosine, want) in trig_cases() {
            let got = x87_trigonometric(&pool(name), cosine, Rounding::Nearest);
            match (got, want) {
                (X87TrigonometricResult::OutOfRange, None) => {}
                (X87TrigonometricResult::Result(result), Some(want)) => {
                    assert_eq!(result, want, "trig {name} cosine={cosine}")
                }
                (X87TrigonometricResult::OutOfRange, Some(_)) => {
                    panic!("trig {name} cosine={cosine}: oracle has result, Rust out-of-range")
                }
                (X87TrigonometricResult::Result(_), None) => {
                    panic!("trig {name} cosine={cosine}: oracle out-of-range, Rust has result")
                }
            }
        }
    }

    #[test]
    fn arctangent_matches_oracle() {
        for (y, x, want) in atan_cases() {
            assert_eq!(
                x87_arctangent(&pool(y), &pool(x), Rounding::Nearest),
                want,
                "atan {y} {x}"
            );
        }
    }
}
