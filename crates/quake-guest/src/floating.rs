// SPDX-License-Identifier: GPL-2.0-or-later
//! Exact binary floating-point (binary32/64/80) model.
//! Port of `src/guest/floating-point/binary.ts`, backed by `BigUint`.

use quake_foundation::biguint::BigUint;

/// Value sign.
pub type Sign = u8;

/// Rounding modes (`rounding()` for control-word bits).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rounding {
    Nearest,
    Down,
    Up,
    Zero,
}

impl Rounding {
    /// `rounding(bits)`: low two control-word bits.
    pub fn from_bits(bits: u8) -> Self {
        match bits & 3 {
            0 => Rounding::Nearest,
            1 => Rounding::Down,
            2 => Rounding::Up,
            _ => Rounding::Zero,
        }
    }
}

/// Format descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BinaryFormat {
    pub precision: u32,
    pub minimum_exponent: i32,
    pub maximum_exponent: i32,
}

pub const BINARY32: BinaryFormat = BinaryFormat {
    precision: 24,
    minimum_exponent: -126,
    maximum_exponent: 127,
};
pub const BINARY64: BinaryFormat = BinaryFormat {
    precision: 53,
    minimum_exponent: -1022,
    maximum_exponent: 1023,
};
pub const BINARY80: BinaryFormat = BinaryFormat {
    precision: 64,
    minimum_exponent: -16382,
    maximum_exponent: 16383,
};

pub const FLAG_INVALID: u8 = 1;
pub const FLAG_DENORMAL_OPERAND: u8 = 2;
pub const FLAG_ZERO_DIVIDE: u8 = 4;
pub const FLAG_OVERFLOW: u8 = 8;
pub const FLAG_UNDERFLOW: u8 = 16;
pub const FLAG_PRECISION: u8 = 32;

/// Binary value (sign/coefficient/exponent model).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BinaryValue {
    Finite {
        sign: Sign,
        coefficient: BigUint,
        exponent: i32,
        denormal: bool,
    },
    Infinity {
        sign: Sign,
    },
    Nan {
        sign: Sign,
        payload: BigUint,
        signaling: bool,
    },
    Unsupported {
        sign: Sign,
    },
}

impl BinaryValue {
    pub fn is_zero(&self) -> bool {
        matches!(self, Self::Finite { coefficient, .. } if coefficient.is_zero())
    }
}

/// Result bundle (`value`, `flags`, `roundedUp`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinaryResult {
    pub value: BinaryValue,
    pub flags: u8,
    pub rounded_up: bool,
}

/// NaN propagation selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NanSelection {
    X87,
    Sse,
}

pub fn zero(sign: Sign) -> BinaryValue {
    BinaryValue::Finite {
        sign,
        coefficient: BigUint::zero(),
        exponent: 0,
        denormal: false,
    }
}

/// The x87 indefinite QNaN.
pub fn indefinite() -> BinaryValue {
    BinaryValue::Nan {
        sign: 1,
        payload: BigUint::from_u64(1 << 62),
        signaling: false,
    }
}

pub fn from_integer(value: i128) -> BinaryValue {
    BinaryValue::Finite {
        sign: if value < 0 { 1 } else { 0 },
        coefficient: BigUint::from_u128(value.unsigned_abs()),
        exponent: 0,
        denormal: false,
    }
}

pub fn negate(value: &BinaryValue) -> BinaryValue {
    match value {
        BinaryValue::Finite {
            sign,
            coefficient,
            exponent,
            denormal,
        } => BinaryValue::Finite {
            sign: if *sign == 0 { 1 } else { 0 },
            coefficient: coefficient.clone(),
            exponent: *exponent,
            denormal: *denormal,
        },
        BinaryValue::Infinity { sign } => BinaryValue::Infinity {
            sign: if *sign == 0 { 1 } else { 0 },
        },
        BinaryValue::Nan {
            sign,
            payload,
            signaling,
        } => BinaryValue::Nan {
            sign: if *sign == 0 { 1 } else { 0 },
            payload: payload.clone(),
            signaling: *signaling,
        },
        BinaryValue::Unsupported { sign } => BinaryValue::Unsupported {
            sign: if *sign == 0 { 1 } else { 0 },
        },
    }
}

pub fn quiet(value: &BinaryValue) -> BinaryValue {
    match value {
        BinaryValue::Nan { sign, payload, .. } => BinaryValue::Nan {
            sign: *sign,
            // TS: `payload | (1n << 62n)` — bitwise OR, not addition. Setting an
            // already-set quiet bit must not carry into bit 63.
            payload: if payload.bit(62) {
                payload.clone()
            } else {
                payload.add(&BigUint::from_u64(1 << 62))
            },
            signaling: false,
        },
        _ => value.clone(),
    }
}

/// Fixed-width unsigned read (`readBits`).
pub fn read_bits(bytes: &[u8]) -> BigUint {
    let mut result = BigUint::zero();
    for byte in bytes.iter().rev() {
        result = result.shl(8).add(&BigUint::from_u64(*byte as u64));
    }
    result
}

/// Fixed-width unsigned write (`writeBits`).
pub fn write_bits(value: &BigUint, byte_length: usize) -> Vec<u8> {
    let mut out = vec![0u8; byte_length];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = (value.shr(i * 8).low_u64() & 0xff) as u8;
    }
    out
}

/// Ratio scaling helper for `round_rational` (`roundedQuotient` inputs).
fn scaled(numerator: &BigUint, denominator: &BigUint, shift: i32) -> (BigUint, BigUint) {
    if shift >= 0 {
        (numerator.shl(shift as usize), denominator.clone())
    } else {
        (numerator.clone(), denominator.shl((-shift) as usize))
    }
}

/// Round a floating-point value of the given width from raw storage bits.
pub fn decode_binary(bits: &BigUint, width: u32) -> BinaryValue {
    let (fraction_bits, storage_bits, exponent_bits) = match width {
        32 => (23usize, 23usize, 8usize),
        64 => (52, 52, 11),
        _ => (63, 64, 15),
    };
    let exponent_mask: u32 = (1 << exponent_bits) - 1;
    let bias: i32 = (1i32 << (exponent_bits - 1)) - 1;
    let sign: Sign = if bits.bit((width - 1) as usize) { 1 } else { 0 };
    let exponent = (bits.shr(storage_bits).low_u64() & exponent_mask as u64) as i64;
    // Fraction excludes the 80-bit integer bit (bit 63), which is the
    // explicit one's place once reassembled below.
    let fraction_mask = if fraction_bits == 64 {
        u64::MAX
    } else {
        (1u64 << fraction_bits) - 1
    };
    let fraction = {
        let (_, remainder) = bits.div_rem(&BigUint::from_u64(1).shl(storage_bits));
        remainder.low_u64() & fraction_mask
    };
    let integer: u64 = if width == 80 {
        if bits.bit(63) {
            1
        } else {
            0
        }
    } else if exponent == 0 {
        0
    } else {
        1
    };
    if width == 80 && exponent != 0 && integer == 0 {
        return BinaryValue::Unsupported { sign };
    }
    if exponent as u32 == exponent_mask {
        if fraction == 0 {
            return BinaryValue::Infinity { sign };
        }
        let payload = BigUint::from_u64(fraction).shl(63 - fraction_bits);
        let signaling = !payload.bit(62);
        return BinaryValue::Nan {
            sign,
            payload,
            signaling,
        };
    }
    let coefficient =
        BigUint::from_u64(fraction).add(&BigUint::from_u64(integer).shl(fraction_bits));
    let denormal = exponent == 0 && !coefficient.is_zero() && integer == 0;
    let exponent =
        ((if exponent == 0 { 1 } else { exponent }) - bias as i64 - fraction_bits as i64) as i32;
    BinaryValue::Finite {
        sign,
        coefficient,
        exponent,
        denormal,
    }
}

/// `decodeBinary32` (f32 word).
pub fn decode_binary32(bits: u32) -> BinaryValue {
    decode_binary(&BigUint::from_u64(bits as u64), 32)
}

fn compare_scaled(left: &BigUint, right: &BigUint, shift: i32) -> std::cmp::Ordering {
    let (a, b) = if shift >= 0 {
        (left.shl(shift as usize), right.clone())
    } else {
        (left.clone(), right.shl((-shift) as usize))
    };
    a.cmp_abs(&b)
}

fn ratio_exponent(numerator: &BigUint, denominator: &BigUint) -> i32 {
    let mut exponent = numerator.bit_length() as i32 - denominator.bit_length() as i32;
    if compare_scaled(numerator, denominator, -exponent) == std::cmp::Ordering::Less {
        exponent -= 1;
    }
    exponent
}

fn rounded_quotient(
    numerator: &BigUint,
    denominator: &BigUint,
    sign: Sign,
    mode: Rounding,
) -> (BigUint, bool, bool) {
    let (quotient, remainder) = numerator.div_rem(denominator);
    let inexact = !remainder.is_zero();
    let up = inexact
        && match mode {
            Rounding::Nearest => {
                let twice = remainder.shl(1);
                match twice.cmp_abs(denominator) {
                    std::cmp::Ordering::Greater => true,
                    std::cmp::Ordering::Equal => quotient.bit(0),
                    std::cmp::Ordering::Less => false,
                }
            }
            Rounding::Up => sign == 0,
            Rounding::Down => sign == 1,
            Rounding::Zero => false,
        };
    (
        if up {
            quotient.add(&BigUint::from_u64(1))
        } else {
            quotient
        },
        inexact,
        up,
    )
}

/// `roundRational`: exact rational rounding into a format.
pub fn round_rational(
    sign: Sign,
    numerator: &BigUint,
    denominator: &BigUint,
    exponent: i32,
    format: BinaryFormat,
    mode: Rounding,
) -> BinaryResult {
    if numerator.is_zero() {
        return BinaryResult {
            value: zero(sign),
            flags: 0,
            rounded_up: false,
        };
    }
    let top = ratio_exponent(numerator, denominator) + exponent;
    let quantum = (top - format.precision as i32 + 1)
        .max(format.minimum_exponent - format.precision as i32 + 1);
    let shift = exponent - quantum;
    let (numerator2, denominator2) = scaled(numerator, denominator, shift);
    let (quotient, inexact, up) = rounded_quotient(&numerator2, &denominator2, sign, mode);
    let result_top = quotient.bit_length() as i32 - 1 + quantum;
    if result_top > format.maximum_exponent {
        let infinite = mode == Rounding::Nearest
            || (mode == Rounding::Up && sign == 0)
            || (mode == Rounding::Down && sign == 1);
        let value = if infinite {
            BinaryValue::Infinity { sign }
        } else {
            let max = BigUint::from_u64(1)
                .shl(format.precision as usize)
                .sub(&BigUint::from_u64(1));
            BinaryValue::Finite {
                sign,
                coefficient: max,
                exponent: format.maximum_exponent - format.precision as i32 + 1,
                denormal: false,
            }
        };
        return BinaryResult {
            value,
            flags: FLAG_OVERFLOW | FLAG_PRECISION,
            rounded_up: infinite,
        };
    }
    let tiny = result_top < format.minimum_exponent;
    BinaryResult {
        value: BinaryValue::Finite {
            sign,
            coefficient: quotient.clone(),
            exponent: quantum,
            denormal: tiny && !quotient.is_zero(),
        },
        flags: if inexact {
            FLAG_PRECISION | if tiny { FLAG_UNDERFLOW } else { 0 }
        } else {
            0
        },
        rounded_up: up,
    }
}

/// `convertBinary`.
pub fn convert_binary(value: &BinaryValue, format: BinaryFormat, mode: Rounding) -> BinaryResult {
    match value {
        BinaryValue::Unsupported { .. } => BinaryResult {
            value: indefinite(),
            flags: FLAG_INVALID,
            rounded_up: false,
        },
        BinaryValue::Nan { signaling, .. } => BinaryResult {
            value: quiet(value),
            flags: if *signaling { FLAG_INVALID } else { 0 },
            rounded_up: false,
        },
        BinaryValue::Infinity { .. } => BinaryResult {
            value: value.clone(),
            flags: 0,
            rounded_up: false,
        },
        BinaryValue::Finite {
            sign,
            coefficient,
            exponent,
            ..
        } => round_rational(
            *sign,
            coefficient,
            &BigUint::from_u64(1),
            *exponent,
            format,
            mode,
        ),
    }
}

/// `encodeBinary`: storage bits as a `BigUint`.
pub fn encode_binary(value: &BinaryValue, width: u32) -> BigUint {
    let (fraction_bits, storage_bits, exponent_mask) = match width {
        32 => (23usize, 23usize, 255u64),
        64 => (52, 52, 2047),
        _ => (63, 64, 32767),
    };
    let (format, sign_shift) = match width {
        32 => (BINARY32, 31u32),
        64 => (BINARY64, 63),
        _ => (BINARY80, 79),
    };
    let explicit = if width == 80 {
        BigUint::from_u64(1).shl(63)
    } else {
        BigUint::zero()
    };
    let pack = |sign: u8, exponent: u64, fraction: BigUint| -> BigUint {
        let sign_bit = BigUint::from_u64(1).shl(sign_shift as usize);
        (if sign == 1 { sign_bit } else { BigUint::zero() })
            .add(&BigUint::from_u64(exponent).shl(storage_bits))
            .add(&fraction)
    };
    match value {
        BinaryValue::Unsupported { .. } => encode_binary(&indefinite(), width),
        BinaryValue::Infinity { sign } => pack(*sign, exponent_mask, explicit),
        BinaryValue::Nan { sign, payload, .. } => {
            let mut payload = payload.shr(63 - fraction_bits);
            if payload.is_zero() {
                payload = BigUint::from_u64(1);
            }
            pack(*sign, exponent_mask, explicit.add(&payload))
        }
        BinaryValue::Finite {
            sign,
            coefficient,
            exponent,
            ..
        } => {
            if coefficient.is_zero() {
                if *sign == 1 {
                    return BigUint::from_u64(1).shl(sign_shift as usize);
                }
                return BigUint::zero();
            }
            let top = coefficient.bit_length() as i32 - 1 + exponent;
            let quantum =
                (top - fraction_bits as i32).max(format.minimum_exponent - fraction_bits as i32);
            let shift = exponent - quantum;
            let significand = if shift >= 0 {
                coefficient.shl(shift as usize)
            } else {
                coefficient.shr((-shift) as usize)
            };
            let exponent_field = if top < format.minimum_exponent {
                0
            } else {
                (top + (1 - format.minimum_exponent)) as u64
            };
            let fraction = if width == 80 {
                significand
            } else {
                let (_, remainder) = significand.div_rem(&BigUint::from_u64(1).shl(fraction_bits));
                remainder
            };
            pack(*sign, exponent_field, fraction)
        }
    }
}

fn propagate_nan(
    left: &BinaryValue,
    right: &BinaryValue,
    selection: NanSelection,
) -> Option<BinaryResult> {
    if matches!(left, BinaryValue::Unsupported { .. })
        || matches!(right, BinaryValue::Unsupported { .. })
    {
        return Some(BinaryResult {
            value: indefinite(),
            flags: FLAG_INVALID,
            rounded_up: false,
        });
    }
    if !matches!(left, BinaryValue::Nan { .. }) && !matches!(right, BinaryValue::Nan { .. }) {
        return None;
    }
    let flags = match (left, right) {
        (
            BinaryValue::Nan {
                signaling: true, ..
            },
            _,
        )
        | (
            _,
            BinaryValue::Nan {
                signaling: true, ..
            },
        ) => FLAG_INVALID,
        _ => 0,
    };
    let selected = match (left, right) {
        (BinaryValue::Nan { .. }, _) => left,
        (_, BinaryValue::Nan { .. }) => right,
        _ => left,
    };
    let mut selected = selected.clone();
    if selection == NanSelection::X87 {
        if let (
            BinaryValue::Nan {
                signaling: l_signaling,
                payload: l_payload,
                sign: l_sign,
            },
            BinaryValue::Nan {
                signaling: r_signaling,
                payload: r_payload,
                sign: r_sign,
            },
        ) = (left, right)
        {
            if l_signaling != r_signaling {
                selected = if *l_signaling {
                    right.clone()
                } else {
                    left.clone()
                };
            } else if r_payload.cmp_abs(l_payload) == std::cmp::Ordering::Greater
                || (r_payload == l_payload && r_sign < l_sign)
            {
                selected = right.clone();
            }
        }
    }
    Some(BinaryResult {
        value: quiet(&selected),
        flags,
        rounded_up: false,
    })
}

fn source_flags(left: &BinaryValue, right: &BinaryValue) -> u8 {
    let mut flags = 0u8;
    if matches!(left, BinaryValue::Finite { denormal: true, .. })
        || matches!(right, BinaryValue::Finite { denormal: true, .. })
    {
        flags |= FLAG_DENORMAL_OPERAND;
    }
    flags
}

fn with_flags(mut result: BinaryResult, flags: u8) -> BinaryResult {
    result.flags |= flags;
    result
}

/// Arithmetic operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOperation {
    Add,
    Subtract,
    Multiply,
    Divide,
}

/// `arithmetic` (add/subtract/multiply/divide with x87/SSE NaN rules).
pub fn arithmetic(
    operation: BinaryOperation,
    left: &BinaryValue,
    right: &BinaryValue,
    format: BinaryFormat,
    mode: Rounding,
    selection: NanSelection,
) -> BinaryResult {
    if let Some(nan) = propagate_nan(left, right, selection) {
        return nan;
    }
    let source = source_flags(left, right);
    let pair = (left, right);
    let (left_sign, right_sign) = (
        match pair.0 {
            BinaryValue::Finite { sign, .. } | BinaryValue::Infinity { sign, .. } => *sign,
            _ => 0,
        },
        match pair.1 {
            BinaryValue::Finite { sign, .. } | BinaryValue::Infinity { sign, .. } => *sign,
            _ => 0,
        },
    );
    let right_sign = if operation == BinaryOperation::Subtract {
        if right_sign == 0 {
            1
        } else {
            0
        }
    } else {
        right_sign
    };
    match operation {
        BinaryOperation::Add | BinaryOperation::Subtract => {
            let left_inf = matches!(left, BinaryValue::Infinity { .. });
            let right_inf = matches!(right, BinaryValue::Infinity { .. });
            if left_inf || right_inf {
                let result = if left_inf && right_inf && left_sign != right_sign {
                    BinaryResult {
                        value: indefinite(),
                        flags: FLAG_INVALID,
                        rounded_up: false,
                    }
                } else if left_inf {
                    BinaryResult {
                        value: left.clone(),
                        flags: 0,
                        rounded_up: false,
                    }
                } else {
                    BinaryResult {
                        value: BinaryValue::Infinity { sign: right_sign },
                        flags: 0,
                        rounded_up: false,
                    }
                };
                return with_flags(result, source);
            }
            let (left_coeff, left_exp) = match left {
                BinaryValue::Finite {
                    coefficient,
                    exponent,
                    ..
                } => (coefficient, *exponent),
                _ => unreachable!(),
            };
            let (right_coeff, right_exp) = match right {
                BinaryValue::Finite {
                    coefficient,
                    exponent,
                    ..
                } => (coefficient, *exponent),
                _ => unreachable!(),
            };
            let exponent = left_exp.min(right_exp);
            let a = left_coeff.shl((left_exp - exponent) as usize);
            let b = right_coeff.shl((right_exp - exponent) as usize);
            // Signed sum on magnitudes.
            let (magnitude, sign) = {
                let a_signed = left_sign != 1;
                let b_signed = right_sign != 1;
                match (a_signed, b_signed) {
                    (true, true) => (a.add(&b), 0u8),
                    (false, false) => (a.add(&b), 1),
                    (true, false) => match a.cmp_abs(&b) {
                        std::cmp::Ordering::Less => (b.sub(&a), 1),
                        _ => (a.sub(&b), 0),
                    },
                    (false, true) => match a.cmp_abs(&b) {
                        std::cmp::Ordering::Less => (b.sub(&a), 0),
                        _ => (a.sub(&b), 1),
                    },
                }
            };
            let zero_sign = if magnitude.is_zero() {
                if left_sign == right_sign {
                    left_sign
                } else if mode == Rounding::Down {
                    1
                } else {
                    0
                }
            } else {
                sign
            };
            let rounded = round_rational(
                zero_sign,
                &magnitude,
                &BigUint::from_u64(1),
                exponent,
                format,
                mode,
            );
            with_flags(rounded, source)
        }
        BinaryOperation::Multiply => {
            let sign = if left_sign == right_sign { 0 } else { 1 };
            let left_inf = matches!(left, BinaryValue::Infinity { .. });
            let right_inf = matches!(right, BinaryValue::Infinity { .. });
            let left_zero = left.is_zero();
            let right_zero = right.is_zero();
            if left_inf || right_inf {
                let result = if left_zero || right_zero {
                    BinaryResult {
                        value: indefinite(),
                        flags: FLAG_INVALID,
                        rounded_up: false,
                    }
                } else {
                    BinaryResult {
                        value: BinaryValue::Infinity { sign },
                        flags: 0,
                        rounded_up: false,
                    }
                };
                return with_flags(result, source);
            }
            let (left_coeff, left_exp) = match left {
                BinaryValue::Finite {
                    coefficient,
                    exponent,
                    ..
                } => (coefficient, *exponent),
                _ => unreachable!(),
            };
            let (right_coeff, right_exp) = match right {
                BinaryValue::Finite {
                    coefficient,
                    exponent,
                    ..
                } => (coefficient, *exponent),
                _ => unreachable!(),
            };
            let rounded = round_rational(
                sign,
                &left_coeff.mul(right_coeff),
                &BigUint::from_u64(1),
                left_exp + right_exp,
                format,
                mode,
            );
            with_flags(rounded, source)
        }
        BinaryOperation::Divide => {
            let sign = if left_sign == right_sign { 0 } else { 1 };
            let left_inf = matches!(left, BinaryValue::Infinity { .. });
            let right_inf = matches!(right, BinaryValue::Infinity { .. });
            if left_inf && right_inf {
                return with_flags(
                    BinaryResult {
                        value: indefinite(),
                        flags: FLAG_INVALID,
                        rounded_up: false,
                    },
                    source,
                );
            }
            if left_inf {
                return with_flags(
                    BinaryResult {
                        value: BinaryValue::Infinity { sign },
                        flags: 0,
                        rounded_up: false,
                    },
                    source,
                );
            }
            if right_inf {
                return with_flags(
                    BinaryResult {
                        value: zero(sign),
                        flags: 0,
                        rounded_up: false,
                    },
                    source,
                );
            }
            let (left_coeff, left_exp) = match left {
                BinaryValue::Finite {
                    coefficient,
                    exponent,
                    ..
                } => (coefficient, *exponent),
                _ => unreachable!(),
            };
            let (right_coeff, right_exp) = match right {
                BinaryValue::Finite {
                    coefficient,
                    exponent,
                    ..
                } => (coefficient, *exponent),
                _ => unreachable!(),
            };
            if right_coeff.is_zero() {
                let (value, flags) = if left_coeff.is_zero() {
                    (indefinite(), FLAG_INVALID)
                } else {
                    (BinaryValue::Infinity { sign }, FLAG_ZERO_DIVIDE)
                };
                return with_flags(
                    BinaryResult {
                        value,
                        flags,
                        rounded_up: false,
                    },
                    source,
                );
            }
            let rounded = round_rational(
                sign,
                left_coeff,
                right_coeff,
                left_exp - right_exp,
                format,
                mode,
            );
            with_flags(rounded, source)
        }
    }
}

/// Ordering for `compareBinary`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOrdering {
    Less,
    Equal,
    Greater,
    Unordered,
}

/// `compareBinary`.
pub fn compare_binary(left: &BinaryValue, right: &BinaryValue) -> BinaryOrdering {
    if matches!(
        left,
        BinaryValue::Nan { .. } | BinaryValue::Unsupported { .. }
    ) || matches!(
        right,
        BinaryValue::Nan { .. } | BinaryValue::Unsupported { .. }
    ) {
        return BinaryOrdering::Unordered;
    }
    if let (
        BinaryValue::Finite { coefficient: l, .. },
        BinaryValue::Finite { coefficient: r, .. },
    ) = (left, right)
    {
        if l.is_zero() && r.is_zero() {
            return BinaryOrdering::Equal;
        }
    }
    let left_sign = match left {
        BinaryValue::Finite { sign, .. } | BinaryValue::Infinity { sign, .. } => *sign,
        _ => 0,
    };
    let right_sign = match right {
        BinaryValue::Finite { sign, .. } | BinaryValue::Infinity { sign, .. } => *sign,
        _ => 0,
    };
    if left_sign != right_sign {
        return if left_sign == 1 {
            BinaryOrdering::Less
        } else {
            BinaryOrdering::Greater
        };
    }
    let left_inf = matches!(left, BinaryValue::Infinity { .. });
    let right_inf = matches!(right, BinaryValue::Infinity { .. });
    let mut comparison = if left_inf {
        if right_inf {
            std::cmp::Ordering::Equal
        } else {
            std::cmp::Ordering::Greater
        }
    } else if right_inf {
        std::cmp::Ordering::Less
    } else {
        let (l, l_exp) = match left {
            BinaryValue::Finite {
                coefficient,
                exponent,
                ..
            } => (coefficient, *exponent),
            _ => unreachable!(),
        };
        let (r, r_exp) = match right {
            BinaryValue::Finite {
                coefficient,
                exponent,
                ..
            } => (coefficient, *exponent),
            _ => unreachable!(),
        };
        compare_scaled(l, r, l_exp - r_exp)
    };
    if left_sign == 1 {
        comparison = match comparison {
            std::cmp::Ordering::Less => std::cmp::Ordering::Greater,
            std::cmp::Ordering::Greater => std::cmp::Ordering::Less,
            std::cmp::Ordering::Equal => std::cmp::Ordering::Equal,
        };
    }
    match comparison {
        std::cmp::Ordering::Less => BinaryOrdering::Less,
        std::cmp::Ordering::Equal => BinaryOrdering::Equal,
        std::cmp::Ordering::Greater => BinaryOrdering::Greater,
    }
}

/// `integerConversion` (FISTP family semantics).
pub fn integer_conversion(value: &BinaryValue, width: u32, mode: Rounding) -> (i128, u8, bool) {
    let bad = (-(1i128 << (width - 1)), FLAG_INVALID, false);
    let (sign, coefficient, exponent) = match value {
        BinaryValue::Finite {
            sign,
            coefficient,
            exponent,
            ..
        } => (*sign, coefficient, *exponent),
        _ => return bad,
    };
    let (numerator, denominator) = if exponent >= 0 {
        (coefficient.shl(exponent as usize), BigUint::from_u64(1))
    } else {
        (
            coefficient.clone(),
            BigUint::from_u64(1).shl((-exponent) as usize),
        )
    };
    let (quotient, inexact, up) = rounded_quotient(&numerator, &denominator, sign, mode);
    let signed: i128 = {
        let magnitude = quotient.low_u64() as i128;
        if quotient.bit_length() > 127 {
            return bad;
        }
        if sign == 1 {
            -magnitude
        } else {
            magnitude
        }
    };
    if signed < -(1i128 << (width - 1)) || signed >= (1i128 << (width - 1)) {
        return bad;
    }
    (signed, if inexact { FLAG_PRECISION } else { 0 }, up)
}

/// `roundIntegral`.
pub fn round_integral(value: &BinaryValue, mode: Rounding) -> BinaryResult {
    match value {
        BinaryValue::Finite {
            sign,
            coefficient,
            exponent,
            denormal,
        } => {
            if *exponent >= 0 {
                BinaryResult {
                    value: value.clone(),
                    flags: 0,
                    rounded_up: false,
                }
            } else {
                let (quotient, inexact, up) = rounded_quotient(
                    coefficient,
                    &BigUint::from_u64(1).shl((-exponent) as usize),
                    *sign,
                    mode,
                );
                BinaryResult {
                    value: BinaryValue::Finite {
                        sign: *sign,
                        coefficient: quotient,
                        exponent: 0,
                        denormal: false,
                    },
                    flags: (if inexact { FLAG_PRECISION } else { 0 })
                        | (if *denormal { FLAG_DENORMAL_OPERAND } else { 0 }),
                    rounded_up: up,
                }
            }
        }
        _ => convert_binary(value, BINARY80, mode),
    }
}

fn integer_square_root(value: &BigUint) -> BigUint {
    if value.bit_length() < 2 {
        return value.clone();
    }
    let mut estimate = BigUint::from_u64(1).shl(value.bit_length().div_ceil(2));
    loop {
        let (quotient, _) = value.div_rem(&estimate);
        let next = estimate.add(&quotient).shr(1);
        if next.cmp_abs(&estimate) != std::cmp::Ordering::Less {
            return estimate;
        }
        estimate = next;
    }
}

/// `squareRoot` (FSQRT family semantics).
pub fn square_root(value: &BinaryValue, format: BinaryFormat, mode: Rounding) -> BinaryResult {
    match value {
        BinaryValue::Nan { .. } | BinaryValue::Unsupported { .. } => {
            convert_binary(value, format, mode)
        }
        BinaryValue::Finite { coefficient, .. } if coefficient.is_zero() => BinaryResult {
            value: value.clone(),
            flags: 0,
            rounded_up: false,
        },
        BinaryValue::Finite { sign, .. } if *sign == 1 => BinaryResult {
            value: indefinite(),
            flags: FLAG_INVALID,
            rounded_up: false,
        },
        BinaryValue::Infinity { .. } => BinaryResult {
            value: value.clone(),
            flags: 0,
            rounded_up: false,
        },
        BinaryValue::Finite {
            coefficient,
            exponent,
            denormal,
            ..
        } => {
            let top =
                ((coefficient.bit_length() as i32 - 1 + exponent) as f64 / 2.0).floor() as i32;
            let quantum = (top - format.precision as i32 + 1)
                .max(format.minimum_exponent - format.precision as i32 + 1);
            let shift = exponent - quantum * 2;
            let (numerator, denominator) = scaled(coefficient, &BigUint::from_u64(1), shift);
            let (floor, _) = numerator.div_rem(&denominator);
            let floor = integer_square_root(&floor);
            let floor_squared = floor.mul(&floor);
            let inexact = floor_squared.mul(&denominator) != numerator;
            let odd = floor.shl(1).add(&BigUint::from_u64(1));
            let halfway = odd.mul(&odd).mul(&denominator);
            let up = inexact
                && match mode {
                    Rounding::Up => true,
                    Rounding::Nearest => {
                        let four_numerator = numerator.shl(2);
                        match four_numerator.cmp_abs(&halfway) {
                            std::cmp::Ordering::Greater => true,
                            std::cmp::Ordering::Equal => floor.bit(0),
                            std::cmp::Ordering::Less => false,
                        }
                    }
                    _ => false,
                };
            BinaryResult {
                value: BinaryValue::Finite {
                    sign: 0,
                    coefficient: if up {
                        floor.add(&BigUint::from_u64(1))
                    } else {
                        floor
                    },
                    exponent: quantum,
                    denormal: false,
                },
                flags: (if inexact { FLAG_PRECISION } else { 0 })
                    | (if *denormal { FLAG_DENORMAL_OPERAND } else { 0 }),
                rounded_up: up,
            }
        }
    }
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
            "three" => decode_binary(&read_bits(&unhex("00000000000000C00040")), 80),
            "half" => decode_binary(&read_bits(&unhex("0000000000000080FE3F")), 80),
            "negOne" => decode_binary(&read_bits(&unhex("0000000000000080FFBF")), 80),
            "negHalf" => decode_binary(&read_bits(&unhex("0000000000000080FEBF")), 80),
            "denormalMin" => decode_binary(&read_bits(&unhex("01000000000000000000")), 80),
            "zeroPos" => decode_binary(&read_bits(&unhex("00000000000000000000")), 80),
            "zeroNeg" => decode_binary(&read_bits(&unhex("00000000000000000080")), 80),
            "infPos" => decode_binary(&read_bits(&unhex("0000000000000080FF7F")), 80),
            "infNeg" => decode_binary(&read_bits(&unhex("0000000000000080FFFF")), 80),
            "pkt" => decode_binary(&read_bits(&unhex("00000000000000303fff")), 80),
            "b32den" => decode_binary32(0x80000001),
            "b64" => decode_binary(&read_bits(&unhex("0000ecd3d40e")), 64),
            "nanLow" => BinaryValue::Nan {
                sign: 0,
                payload: BigUint::from_u64(5),
                signaling: false,
            },
            "nanSn" => BinaryValue::Nan {
                sign: 1,
                payload: BigUint::from_u64(9),
                signaling: true,
            },
            "snan" => BinaryValue::Nan {
                sign: 1,
                payload: BigUint::from_u64(9),
                signaling: true,
            },
            other => panic!("unknown pool name {other}"),
        }
    }

    include!("floating_goldens.rs");

    #[test]
    fn arithmetic_matches_oracle() {
        for (operation, left, right, format, mode, selection, want) in arity_cases() {
            let got = arithmetic(
                operation,
                &pool(left),
                &pool(right),
                format,
                mode,
                selection,
            );
            assert_eq!(got, want, "{operation:?} {left} {right}");
        }
    }

    #[test]
    fn conversions_match_oracle() {
        for (name, format, mode, want) in convert_cases() {
            let got = convert_binary(&pool(name), format, mode);
            assert_eq!(got, want, "convert {name}");
        }
    }

    #[test]
    fn integer_conversions_match_oracle() {
        for (name, width, mode, want_value, want_flags, want_up) in intconv_cases() {
            let (value, flags, up) = integer_conversion(&pool(name), width, mode);
            assert_eq!(value, want_value, "intconv {name}");
            assert_eq!(flags as u64, want_flags, "intconv {name} flags");
            assert_eq!(up, want_up, "intconv {name} up");
        }
    }

    #[test]
    fn integral_rounding_matches_oracle() {
        for (name, mode, want) in integral_cases() {
            assert_eq!(round_integral(&pool(name), mode), want, "integral {name}");
        }
    }

    #[test]
    fn square_roots_match_oracle() {
        for (name, mode, want) in sqrt_cases() {
            assert_eq!(
                square_root(&pool(name), BINARY80, mode),
                want,
                "sqrt {name}"
            );
        }
    }

    #[test]
    fn comparisons_match_oracle() {
        for (left, right, want) in compare_cases() {
            assert_eq!(
                compare_binary(&pool(left), &pool(right)),
                want,
                "cmp {left} {right}"
            );
        }
    }

    #[test]
    fn encodings_match_oracle() {
        for (name, width, want_hex) in encode_cases() {
            let bits = encode_binary(&pool(name), width);
            let bytes = write_bits(
                &bits,
                match width {
                    32 => 4,
                    64 => 8,
                    _ => 10,
                },
            );
            let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
            assert_eq!(hex, want_hex, "encode {name}");
        }
    }
}
