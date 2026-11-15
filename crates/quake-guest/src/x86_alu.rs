// SPDX-License-Identifier: GPL-2.0-or-later
//! x86 ALU/shift/multiply/condition flag semantics.
//! Port of `src/guest/x86/arithmetic.ts` (Intel SDM flag definitions).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    Carry,
    Parity,
    AuxiliaryCarry,
    Zero,
    Sign,
    Overflow,
}

fn flag_mask(flag: Flag) -> u64 {
    match flag {
        Flag::Carry => 0x1,
        Flag::Parity => 0x4,
        Flag::AuxiliaryCarry => 0x10,
        Flag::Zero => 0x40,
        Flag::Sign => 0x80,
        Flag::Overflow => 0x800,
    }
}

/// `GuestFlags` for the arithmetic module: EFLAGS bitmask. Bits this module
/// does not touch are preserved by the operations (undefined-flag behavior).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    pub value: u64,
}

impl Flags {
    pub fn new(value: u64) -> Self {
        Self { value }
    }

    pub fn get(&self, flag: Flag) -> bool {
        (self.value & flag_mask(flag)) != 0
    }

    pub fn set(&mut self, flag: Flag, value: bool) {
        let mask = flag_mask(flag);
        self.value = if value {
            self.value | mask
        } else {
            self.value & !mask
        };
    }
}

fn as_uint(width: u32, value: u64) -> u64 {
    if width >= 64 {
        value
    } else {
        value & ((1u64 << width) - 1)
    }
}

fn as_int(width: u32, value: u64) -> i128 {
    let shift = 128 - width;
    ((value as i128) << shift) >> shift
}

fn parity_flag(byte: u64) -> u32 {
    let mut byte = byte as u32;
    byte ^= byte >> 4;
    ((0x9669u32 >> (byte & 15)) & 1) << 2
}

fn result_bits(width: u32, result: u64) -> u32 {
    (if result == 0 { 0x40 } else { 0 })
        | if as_int(width, result) < 0 { 0x80 } else { 0 }
        | parity_flag(result & 0xff)
}

/// `resultFlags`: ZF/SF/PF from the (masked) value; other bits preserved.
pub fn result_flags(width: u32, value: u64, flags: &mut Flags) {
    flags.value = (flags.value & !0xc4) | result_bits(width, as_uint(width, value)) as u64;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

/// `alu`: arithmetic/logical operation with full flag definitions
/// (Intel SDM Volume 2). Returns the masked (as-unsigned) result.
pub fn alu(operation: AluOperation, width: u32, left: u64, right: u64, flags: &mut Flags) -> u64 {
    let (a, b) = (as_uint(width, left), as_uint(width, right));
    let sign = 1u64 << (width - 1);
    let mut bits: u32 = 0;
    let mut mask = 0x8d5u64;
    let full: i128;
    match operation {
        AluOperation::Add | AluOperation::Adc => {
            let incoming = if operation == AluOperation::Adc && flags.get(Flag::Carry) {
                1u128
            } else {
                0
            };
            full = (a as u128 + b as u128 + incoming) as i128;
            if full >= (1i128 << width) {
                bits |= 1;
            }
            if !(a ^ b) as u128 & ((a as u128 ^ full as u128) & sign as u128) != 0 {
                bits |= 0x800;
            }
            if (a & 15) + (b & 15) + (incoming as u64) > 15 {
                bits |= 0x10;
            }
        }
        AluOperation::Sub | AluOperation::Cmp | AluOperation::Sbb => {
            let incoming = if operation == AluOperation::Sbb && flags.get(Flag::Carry) {
                1i128
            } else {
                0
            };
            full = a as i128 - b as i128 - incoming;
            if full < 0 {
                bits |= 1;
            }
            if (a as i128 ^ b as i128) & ((a as i128 ^ full) & sign as i128) != 0 {
                bits |= 0x800;
            }
            if ((a & 15) as i128) < (b & 15) as i128 + incoming {
                bits |= 0x10;
            }
        }
        AluOperation::And | AluOperation::Test => {
            full = (a & b) as i128;
            mask = 0x8c5;
        }
        AluOperation::Or => {
            full = (a | b) as i128;
            mask = 0x8c5;
        }
        AluOperation::Xor => {
            full = (a ^ b) as i128;
            mask = 0x8c5;
        }
    }
    let result = as_uint(width, full as u64);
    flags.value = (flags.value & !mask) | (bits | result_bits(width, result)) as u64;
    result
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShiftOperation {
    Rol,
    Ror,
    Rcl,
    Rcr,
    Shl,
    Shr,
    Sar,
}

fn as_uint128(width: u32, value: u128) -> u64 {
    if width >= 64 {
        value as u64
    } else {
        (value & ((1u128 << width) - 1)) as u64
    }
}

/// `shift`: masked-count shift/rotate semantics (Intel SDM Volume 2).
/// Returns the masked result; undefined flags keep their prior bits.
/// u128 carries the intermediate precision of TS BigInt shifts.
pub fn shift(
    operation: ShiftOperation,
    width: u32,
    value: u64,
    count: u32,
    flags: &mut Flags,
) -> u64 {
    let masked = if width == 64 { count & 63 } else { count & 31 };
    let rotate = matches!(
        operation,
        ShiftOperation::Rol | ShiftOperation::Ror | ShiftOperation::Rcl | ShiftOperation::Rcr
    );
    let through_carry = matches!(operation, ShiftOperation::Rcl | ShiftOperation::Rcr);
    let effective = if rotate {
        masked % (width + if through_carry { 1 } else { 0 })
    } else {
        masked
    };
    let mut result = as_uint(width, value);
    if effective == 0 {
        if masked != 0 && operation == ShiftOperation::Rol {
            flags.set(Flag::Carry, (result & 1) != 0);
        }
        if masked != 0 && operation == ShiftOperation::Ror {
            flags.set(Flag::Carry, (result & (1u64 << (width - 1))) != 0);
        }
        return result;
    }
    let sign = 1u64 << (width - 1);
    let original_sign = (result & sign) != 0;
    let mut carry = flags.get(Flag::Carry);
    let amount = effective;
    match operation {
        ShiftOperation::Rol => {
            result = as_uint128(
                width,
                ((result as u128) << amount) | ((result as u128) >> (width - effective)),
            );
            carry = (result & 1) != 0;
        }
        ShiftOperation::Ror => {
            result = as_uint128(
                width,
                ((result as u128) >> amount) | ((result as u128) << (width - effective)),
            );
            carry = (result & sign) != 0;
        }
        ShiftOperation::Rcl | ShiftOperation::Rcr => {
            let extended: u128 = ((result as u128) << 1) | if carry { 1 } else { 0 };
            let other = width + 1 - effective;
            let mask_wide: u128 = (1u128 << (width + 1)) - 1;
            let rotated = if operation == ShiftOperation::Rcl {
                (extended.wrapping_shl(amount) | (extended >> other)) & mask_wide
            } else {
                ((extended >> amount) | extended.wrapping_shl(other)) & mask_wide
            };
            result = (rotated >> 1) as u64;
            carry = (rotated & 1) != 0;
        }
        ShiftOperation::Shl => {
            if effective < width {
                carry = ((result >> (width - effective)) & 1) != 0;
            }
            result = as_uint128(width, (result as u128) << amount);
        }
        ShiftOperation::Shr => {
            if effective < width {
                carry = ((result >> (amount - 1)) & 1) != 0;
            }
            result >>= amount;
        }
        ShiftOperation::Sar => {
            carry = if effective >= width {
                original_sign
            } else {
                ((result >> (amount - 1)) & 1) != 0
            };
            result = as_uint(width, (as_int(width, result) >> amount) as u64);
        }
    }
    if rotate || effective < width || operation == ShiftOperation::Sar {
        flags.set(Flag::Carry, carry);
    }
    if !rotate {
        result_flags(width, result, flags);
    }
    if masked == 1 {
        match operation {
            ShiftOperation::Rol | ShiftOperation::Rcl | ShiftOperation::Shl => {
                flags.set(Flag::Overflow, ((result & sign) != 0) != carry);
            }
            ShiftOperation::Ror | ShiftOperation::Rcr => {
                flags.set(
                    Flag::Overflow,
                    ((result & sign) != 0) != ((result & (sign >> 1)) != 0),
                );
            }
            ShiftOperation::Shr => flags.set(Flag::Overflow, original_sign),
            ShiftOperation::Sar => flags.set(Flag::Overflow, false),
        }
    }
    result
}

/// `signedMultiply` (IMUL r/m): low half + carry/overflow when widened.
pub fn signed_multiply(width: u32, left: u64, right: u64, flags: &mut Flags) -> u64 {
    let full = as_int(width, left) * as_int(width, right);
    let result = as_uint(width, full as u64);
    let overflow = as_int(width, result) != full;
    flags.set(Flag::Carry, overflow);
    flags.set(Flag::Overflow, overflow);
    result
}

/// `condition`: Jcc condition-code evaluation (`code` 0..16).
pub fn condition(code: u8, flags: &Flags) -> Result<bool, String> {
    Ok(match code {
        0 => flags.get(Flag::Overflow),
        1 => !flags.get(Flag::Overflow),
        2 => flags.get(Flag::Carry),
        3 => !flags.get(Flag::Carry),
        4 => flags.get(Flag::Zero),
        5 => !flags.get(Flag::Zero),
        6 => flags.get(Flag::Carry) || flags.get(Flag::Zero),
        7 => !flags.get(Flag::Carry) && !flags.get(Flag::Zero),
        8 => flags.get(Flag::Sign),
        9 => !flags.get(Flag::Sign),
        10 => flags.get(Flag::Parity),
        11 => !flags.get(Flag::Parity),
        12 => flags.get(Flag::Sign) != flags.get(Flag::Overflow),
        13 => flags.get(Flag::Sign) == flags.get(Flag::Overflow),
        14 => flags.get(Flag::Zero) || flags.get(Flag::Sign) != flags.get(Flag::Overflow),
        15 => !flags.get(Flag::Zero) && flags.get(Flag::Sign) == flags.get(Flag::Overflow),
        other => return Err(format!("Invalid condition code {other}")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    include!("x86_alu_goldens.rs");

    fn alu_op(name: &str) -> AluOperation {
        match name {
            "add" => AluOperation::Add,
            "or" => AluOperation::Or,
            "adc" => AluOperation::Adc,
            "sbb" => AluOperation::Sbb,
            "and" => AluOperation::And,
            "sub" => AluOperation::Sub,
            "xor" => AluOperation::Xor,
            "cmp" => AluOperation::Cmp,
            "test" => AluOperation::Test,
            other => panic!("unknown alu op {other}"),
        }
    }

    fn shift_op(name: &str) -> ShiftOperation {
        match name {
            "rol" => ShiftOperation::Rol,
            "ror" => ShiftOperation::Ror,
            "rcl" => ShiftOperation::Rcl,
            "rcr" => ShiftOperation::Rcr,
            "shl" => ShiftOperation::Shl,
            "shr" => ShiftOperation::Shr,
            "sar" => ShiftOperation::Sar,
            other => panic!("unknown shift op {other}"),
        }
    }

    #[test]
    fn alu_matches_oracle() {
        for (op, width, left, right, carry, want_result, want_flags) in alu_cases() {
            let mut flags = Flags::new(carry);
            let got = alu(alu_op(op), width, left, right, &mut flags);
            assert_eq!(got, want_result, "alu {op} w{width} {left:#x} {right:#x}");
            assert_eq!(flags.value, want_flags, "alu {op} w{width} flags");
        }
    }

    #[test]
    fn shift_matches_oracle() {
        for (op, width, value, count, carry, want_result, want_flags) in shift_cases() {
            let mut flags = Flags::new(carry | 0x800);
            let got = shift(shift_op(op), width, value, count, &mut flags);
            assert_eq!(got, want_result, "shift {op} w{width} {value:#x} c{count}");
            assert_eq!(
                flags.value, want_flags,
                "shift {op} w{width} c{count} flags"
            );
        }
    }

    #[test]
    fn multiply_matches_oracle() {
        for (width, left, right, want_result, want_flags) in multiply_cases() {
            let mut flags = Flags::new(0x800);
            let got = signed_multiply(width, left, right, &mut flags);
            assert_eq!(got, want_result, "imul w{width} {left:#x} {right:#x}");
            assert_eq!(flags.value, want_flags, "imul w{width} flags");
        }
    }

    #[test]
    fn condition_matches_oracle() {
        for (code, value, want) in condition_cases() {
            assert_eq!(
                condition(code, &Flags::new(value)),
                Ok(want),
                "condition {code} flags {value:#x}"
            );
        }
    }
}
