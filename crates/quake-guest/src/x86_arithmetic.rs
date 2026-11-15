// SPDX-License-Identifier: GPL-2.0-or-later
//! x86 integer ALU semantics (flags, shifts, multiply, conditions).
//! Port of `src/guest/x86/arithmetic.ts` (Intel SDM Vol. 2 flag rules).

/// Flag masks (`registers.ts` `flagMask`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum X86Flag {
    Carry,
    Parity,
    AuxiliaryCarry,
    Zero,
    Sign,
    Trap,
    Interrupt,
    Direction,
    Overflow,
}

impl X86Flag {
    pub fn mask(self) -> u64 {
        match self {
            Self::Carry => 0x1,
            Self::Parity => 0x4,
            Self::AuxiliaryCarry => 0x10,
            Self::Zero => 0x40,
            Self::Sign => 0x80,
            Self::Trap => 0x100,
            Self::Interrupt => 0x200,
            Self::Direction => 0x400,
            Self::Overflow => 0x800,
        }
    }
}

/// Flags value with typed access (`GuestFlags` in `contracts.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct X86Flags {
    pub value: u64,
}

impl X86Flags {
    pub fn new(value: u64) -> Self {
        Self { value }
    }

    pub fn get(&self, flag: X86Flag) -> bool {
        self.value & flag.mask() != 0
    }

    pub fn set(&mut self, flag: X86Flag, value: bool) {
        if value {
            self.value |= flag.mask();
        } else {
            self.value &= !flag.mask();
        }
    }
}

/// `condition` error (`RangeError: Invalid condition code`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum X86ArithmeticError {
    InvalidConditionCode(u32),
}

impl std::fmt::Display for X86ArithmeticError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidConditionCode(code) => write!(f, "Invalid condition code {code}"),
        }
    }
}

impl std::error::Error for X86ArithmeticError {}

fn width_mask(width: u32) -> u64 {
    if width == 64 {
        u64::MAX
    } else {
        ((1u128 << width) - 1) as u64
    }
}

/// Even parity of the low byte (`parityFlag`).
fn parity_flag(byte: u8) -> u64 {
    if byte.count_ones().is_multiple_of(2) {
        0x4
    } else {
        0
    }
}

fn result_bits(width: u32, result: u64) -> u64 {
    (if result == 0 { 0x40 } else { 0 })
        | (if (result >> (width - 1)) & 1 == 1 {
            0x80
        } else {
            0
        })
        | parity_flag(result as u8)
}

/// `resultFlags`: SF/ZF/PF from the result; all other flags preserved.
pub fn result_flags(width: u32, value: u64, flags: &mut X86Flags) {
    flags.value = (flags.value & !0xc4) | result_bits(width, value);
}

/// ALU operation (`AluOperation`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AluOperation {
    Add,
    Or,
    Adc,
    Sbb,
    And,
    Sub,
    Xor,
    Cmp,
    Test,
}

/// `alu`: returns the masked result and updates CF/OF/AF/SF/ZF/PF.
pub fn alu(op: AluOperation, width: u32, left: u64, right: u64, flags: &mut X86Flags) -> u64 {
    let mask = width_mask(width);
    let a = left & mask;
    let b = right & mask;
    let (full, bits, flag_mask): (u128, u64, u64) = match op {
        AluOperation::Add | AluOperation::Adc => {
            let incoming: u128 = if op == AluOperation::Adc && flags.get(X86Flag::Carry) {
                1
            } else {
                0
            };
            let full = a as u128 + b as u128 + incoming;
            let mut bits = 0u64;
            if full >= (1u128 << width) {
                bits |= 1;
            }
            if (!(a ^ b) & (a ^ (full as u64)) & (1u64 << (width - 1))) != 0 {
                bits |= 0x800;
            }
            if (a & 15) + (b & 15) + incoming as u64 > 15 {
                bits |= 0x10;
            }
            (full, bits, 0x8d5)
        }
        AluOperation::Sub | AluOperation::Cmp | AluOperation::Sbb => {
            let incoming: u128 = if op == AluOperation::Sbb && flags.get(X86Flag::Carry) {
                1
            } else {
                0
            };
            let full = a as i128 - b as i128 - incoming as i128;
            let mut bits = 0u64;
            if full < 0 {
                bits |= 1;
            }
            if ((a ^ b) & (a ^ (full as u64)) & (1u64 << (width - 1))) != 0 {
                bits |= 0x800;
            }
            if (a & 15) < (b & 15) + incoming as u64 {
                bits |= 0x10;
            }
            (full as u128, bits, 0x8d5)
        }
        AluOperation::And | AluOperation::Test => ((a & b) as u128, 0, 0x8c5),
        AluOperation::Or => ((a | b) as u128, 0, 0x8c5),
        AluOperation::Xor => ((a ^ b) as u128, 0, 0x8c5),
    };
    let result = full & (mask as u128);
    flags.value = (flags.value & !flag_mask) | (bits | result_bits(width, result as u64));
    result as u64
}

/// Shift operation (`ShiftOperation`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShiftOperation {
    Rol,
    Ror,
    Rcl,
    Rcr,
    Shl,
    Shr,
    Sar,
}

/// `shift`: Intel masked-count semantics; OF is defined only for count 1.
pub fn shift(op: ShiftOperation, width: u32, value: u64, count: u32, flags: &mut X86Flags) -> u64 {
    let masked = count & if width == 64 { 63 } else { 31 };
    let rotate = matches!(
        op,
        ShiftOperation::Rol | ShiftOperation::Ror | ShiftOperation::Rcl | ShiftOperation::Rcr
    );
    let through_carry = matches!(op, ShiftOperation::Rcl | ShiftOperation::Rcr);
    let effective = if rotate {
        masked % (width + if through_carry { 1 } else { 0 })
    } else {
        masked
    };
    let mask = width_mask(width);
    let mut result = value & mask;
    if effective == 0 {
        if masked != 0 && op == ShiftOperation::Rol {
            flags.set(X86Flag::Carry, result & 1 != 0);
        }
        if masked != 0 && op == ShiftOperation::Ror {
            flags.set(X86Flag::Carry, result & (1u64 << (width - 1)) != 0);
        }
        return result;
    }
    let sign = 1u64 << (width - 1);
    let original_sign = result & sign != 0;
    let mut carry = flags.get(X86Flag::Carry);
    match op {
        ShiftOperation::Rol => {
            result = (result << effective) | (result >> (width - effective));
            result &= mask;
            carry = result & 1 != 0;
        }
        ShiftOperation::Ror => {
            result = (result >> effective) | (result << (width - effective));
            result &= mask;
            carry = result & sign != 0;
        }
        ShiftOperation::Rcl | ShiftOperation::Rcr => {
            let extended = ((result as u128) << 1) | if carry { 1u128 } else { 0 };
            let extended = extended & ((1u128 << (width + 1)) - 1);
            let other = width + 1 - effective;
            let rotated = if op == ShiftOperation::Rcl {
                ((extended << effective) | (extended >> other)) & ((1u128 << (width + 1)) - 1)
            } else {
                ((extended >> effective) | (extended << other)) & ((1u128 << (width + 1)) - 1)
            };
            result = (rotated >> 1) as u64;
            carry = (rotated & 1) != 0;
        }
        ShiftOperation::Shl => {
            if effective < width {
                carry = (result >> (width - effective)) & 1 != 0;
            }
            result = ((result as u128) << effective) as u64 & mask;
        }
        ShiftOperation::Shr => {
            if effective < width {
                carry = (result >> (effective - 1)) & 1 != 0;
            }
            result >>= effective;
        }
        ShiftOperation::Sar => {
            carry = if effective >= width {
                original_sign
            } else {
                (result >> (effective - 1)) & 1 != 0
            };
            // arithmetic shift through i128 (sign-extended)
            let widened: i128 = ((result as i128) << (128 - width)) >> (128 - width);
            result = (widened >> effective) as u64 & mask;
        }
    }
    if rotate || effective < width || op == ShiftOperation::Sar {
        flags.set(X86Flag::Carry, carry);
    }
    if !rotate {
        result_flags(width, result, flags);
    }
    if masked == 1 {
        match op {
            ShiftOperation::Rol | ShiftOperation::Rcl | ShiftOperation::Shl => {
                flags.set(X86Flag::Overflow, (result & sign != 0) != carry);
            }
            ShiftOperation::Ror | ShiftOperation::Rcr => {
                flags.set(
                    X86Flag::Overflow,
                    (result & sign != 0) != (result & (sign >> 1) != 0),
                );
            }
            ShiftOperation::Shr => flags.set(X86Flag::Overflow, original_sign),
            ShiftOperation::Sar => flags.set(X86Flag::Overflow, false),
        }
    }
    result
}

/// `signedMultiply`: IMUL; CF=OF=overflow.
pub fn signed_multiply(width: u32, left: u64, right: u64, flags: &mut X86Flags) -> u64 {
    let mask = width_mask(width);
    let sign_extend =
        |value: u64| -> i128 { (((value & mask) as i128) << (128 - width)) >> (128 - width) };
    let full = sign_extend(left) * sign_extend(right);
    let result = (full as u64) & mask;
    let overflow = sign_extend(result) != full;
    flags.set(X86Flag::Carry, overflow);
    flags.set(X86Flag::Overflow, overflow);
    result
}

/// `condition`: SETcc/Jcc condition codes 0..=15.
pub fn condition(code: u32, flags: &X86Flags) -> Result<bool, X86ArithmeticError> {
    let (c, p, z, s, o) = (
        flags.get(X86Flag::Carry),
        flags.get(X86Flag::Parity),
        flags.get(X86Flag::Zero),
        flags.get(X86Flag::Sign),
        flags.get(X86Flag::Overflow),
    );
    Ok(match code {
        0 => o,
        1 => !o,
        2 => c,
        3 => !c,
        4 => z,
        5 => !z,
        6 => c || z,
        7 => !c && !z,
        8 => s,
        9 => !s,
        10 => p,
        11 => !p,
        12 => s != o,
        13 => s == o,
        14 => z || s != o,
        15 => !z && s == o,
        other => return Err(X86ArithmeticError::InvalidConditionCode(other)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    include!("x86_arithmetic_goldens.rs");

    #[test]
    fn alu_matches_oracle() {
        for (op, width, left, right, init, want_result, want_flags) in ALU_CASES {
            let mut flags = X86Flags::new(*init);
            let result = alu(*op, *width, *left, *right, &mut flags);
            assert_eq!(result, *want_result, "{op:?} w{width} {left:#x} {right:#x}");
            assert_eq!(
                flags.value, *want_flags,
                "{op:?} w{width} {left:#x} {right:#x} flags"
            );
        }
    }

    #[test]
    fn shifts_match_oracle() {
        for (op, width, value, count, init, want_result, want_flags) in SHIFT_CASES {
            let mut flags = X86Flags::new(*init);
            let result = shift(*op, *width, *value, *count, &mut flags);
            assert_eq!(result, *want_result, "{op:?} w{width} {value:#x} c{count}");
            assert_eq!(
                flags.value, *want_flags,
                "{op:?} w{width} {value:#x} c{count} flags"
            );
        }
    }

    #[test]
    fn multiplies_match_oracle() {
        for (width, left, right, want_result, want_flags) in MUL_CASES {
            let mut flags = X86Flags::new(0);
            let result = signed_multiply(*width, *left, *right, &mut flags);
            assert_eq!(result, *want_result, "imul w{width} {left:#x} {right:#x}");
            assert_eq!(
                flags.value, *want_flags,
                "imul w{width} {left:#x} {right:#x} flags"
            );
        }
    }

    #[test]
    fn conditions_match_oracle() {
        for (code, init, want) in COND_CASES {
            assert_eq!(
                condition(*code, &X86Flags::new(*init)).unwrap(),
                *want,
                "cc {code}"
            );
        }
        assert_eq!(
            condition(16, &X86Flags::default()),
            Err(X86ArithmeticError::InvalidConditionCode(16))
        );
    }

    #[test]
    fn result_flags_match_oracle() {
        for (width, value, want_flags) in RESULT_FLAGS_CASES {
            let mut flags = X86Flags::new(0x800);
            result_flags(*width, *value, &mut flags);
            assert_eq!(flags.value, *want_flags, "rf w{width} {value:#x}");
        }
    }
}
