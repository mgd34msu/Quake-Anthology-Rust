// SPDX-License-Identifier: GPL-2.0-or-later
//! x87 opcode dispatch (register + memory operands). Port of
//! `src/guest/floating-point/x87.ts` (`execute`): D8/DC/DE arithmetic, D9
//! specials, DD forms, DA/DE compare pops, FCLEX/FINIT/FWAIT, memory
//! operands (env save/load, control/status words, float/integer arithmetic,
//! real/integer loads/stores), and the EFLAGS-touching encodings (FCMOVcc
//! read, FUCOMI/FCOMI write, FNSTSW)).

use quake_foundation::biguint::BigUint;

use crate::fast_arithmetic::{double_to_extended, extended_to_double, fast_arithmetic, in_window};
use crate::floating::{
    arithmetic, compare_binary, convert_binary, decode_binary, encode_binary, integer_conversion,
    read_bits, round_integral, square_root, write_bits, zero, BinaryFormat, BinaryOperation,
    BinaryOrdering, BinaryResult, BinaryValue, NanSelection, Rounding, BINARY32, BINARY64,
    BINARY80, FLAG_DENORMAL_OPERAND, FLAG_INVALID, FLAG_OVERFLOW, FLAG_PRECISION, FLAG_UNDERFLOW,
};
use crate::trigonometric::{x87_arctangent, x87_trigonometric};
use crate::x87::{
    environment_bytes, initialize_x87, physical, pop_x87, push_raw, push_x87, raise,
    read_raw_register, read_x87_register, restore_environment, result_format, set_tag, set_top,
    tag, top, write_raw_register, write_x87_register, X87Error, X87Memory, X87State,
};
use crate::x87_extended::{
    x87_extract, x87_log2, x87_log2_plus_one, x87_remainder, x87_scale, x87_sine_cosine,
    x87_tangent, x87_two_power_minus_one,
};

fn commit(
    state: &mut X87State,
    index: usize,
    result: BinaryResult,
    wrapped: bool,
) -> Result<(), X87Error> {
    raise(state, result.flags, result.rounded_up, wrapped)?;
    write_x87_register(state, index, &result.value)
}

/// EFLAGS view for the EFLAGS-touching x87 encodings (FCMOVcc reads these;
/// FUCOMI/FCOMI writes three of the six `compare` flags).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct X87Flags {
    pub carry: bool,
    pub zero: bool,
    pub parity: bool,
}

/// `compare` with `integerFlags` false (status-word C bits; no EFLAGS write).
fn compare(
    state: &mut X87State,
    right: &BinaryValue,
    unordered_quiet: bool,
) -> Result<(), X87Error> {
    compare_inner(state, right, unordered_quiet, None)
}

/// `compare` with `integerFlags` true (also writes carry/zero/parity).
fn compare_integer_flags(
    state: &mut X87State,
    right: &BinaryValue,
    unordered_quiet: bool,
    flags: &mut X87Flags,
) -> Result<(), X87Error> {
    compare_inner(state, right, unordered_quiet, Some(flags))
}

fn compare_inner(
    state: &mut X87State,
    right: &BinaryValue,
    unordered_quiet: bool,
    mut flags_out: Option<&mut X87Flags>,
) -> Result<(), X87Error> {
    let left = read_x87_register(state, 0)?;
    let unordered = compare_binary(&left, right);
    let invalid_operand = matches!(left, BinaryValue::Unsupported { .. })
        || matches!(right, BinaryValue::Unsupported { .. })
        || (matches!(left, BinaryValue::Nan { .. })
            && (!unordered_quiet
                || matches!(
                    left,
                    BinaryValue::Nan {
                        signaling: true,
                        ..
                    }
                )))
        || (matches!(right, BinaryValue::Nan { .. })
            && (!unordered_quiet
                || matches!(
                    right,
                    BinaryValue::Nan {
                        signaling: true,
                        ..
                    }
                )));
    let flags = if invalid_operand {
        FLAG_INVALID
    } else if matches!(left, BinaryValue::Finite { denormal: true, .. })
        || matches!(right, BinaryValue::Finite { denormal: true, .. })
    {
        FLAG_DENORMAL_OPERAND
    } else {
        0
    };
    raise(state, flags, false, false)?;
    if flags_out.is_none() {
        let bits = match unordered {
            BinaryOrdering::Less => 0x100,
            BinaryOrdering::Equal => 0x4000,
            BinaryOrdering::Unordered => 0x4500,
            BinaryOrdering::Greater => 0,
        };
        state.status_word = (state.status_word & !0x4500) | bits;
    }
    if let Some(flags_out) = flags_out.as_mut() {
        // TS: carry = less|unordered, zero = equal|unordered, parity = unordered;
        // overflow, sign, auxiliary-carry are false (outside X87Flags).
        **flags_out = X87Flags {
            carry: matches!(unordered, BinaryOrdering::Less | BinaryOrdering::Unordered),
            zero: matches!(unordered, BinaryOrdering::Equal | BinaryOrdering::Unordered),
            parity: matches!(unordered, BinaryOrdering::Unordered),
        };
    }
    Ok(())
}

fn float_limit() -> f64 {
    2f64.powi(120)
}

fn float_floor() -> f64 {
    2f64.powi(-120)
}

fn fround(value: f64) -> f64 {
    // Math.fround: round to single precision and widen back.
    value as f32 as f64
}

/// `fastBinaryInstruction`: exact-double fast path for ADD/MUL/SUB/DIV.
/// Returns false (no state change) when the exact path is required.
fn fast_binary_instruction(
    state: &mut X87State,
    group: u8,
    right: f64,
    destination: usize,
    reversed: bool,
    pop: bool,
) -> bool {
    if group == 2 || group == 3 || (state.control_word & 0xc00) != 0 {
        return false;
    }
    let control = (state.control_word >> 8) & 3;
    if control == 1 {
        return false;
    }
    let slot = physical(state, destination);
    if tag(state, slot) == 3 {
        return false;
    }
    let left = extended_to_double(&state.registers, slot);
    if !in_window(left) || !in_window(right) {
        return false;
    }
    let reverse = (group == 5 || group == 7) != reversed;
    let operation: u32 = match group {
        0 => 0,
        1 => 1,
        4 | 5 => 2,
        _ => 3,
    };
    let Some(fast) = fast_arithmetic(
        operation,
        if reverse { right } else { left },
        if reverse { left } else { right },
    ) else {
        return false;
    };
    let mut value = fast.value;
    let mut inexact = fast.error != 0.0;
    let mut up = fast.error != 0.0 && (value > 0.0) == (fast.error < 0.0);
    if control == 0 {
        // PC=24 (single): operands and result must fit binary32.
        if fround(left) != left || fround(right) != right {
            return false;
        }
        if value != 0.0 && (value.abs() > float_limit() || value.abs() < float_floor()) {
            return false;
        }
        let rounded = fround(value);
        if rounded != value {
            inexact = true;
            up = rounded.abs() > value.abs();
            value = rounded;
        }
    } else if control == 3 && inexact {
        return false;
    }
    if inexact && (state.control_word & FLAG_PRECISION as u16) == 0 {
        return false;
    }
    state.status_word = (state.status_word & !0x200)
        | if up { 0x200 } else { 0 }
        | if inexact { FLAG_PRECISION as u16 } else { 0 };
    double_to_extended(&mut state.registers, slot, value);
    set_tag(state, slot, if value == 0.0 { 1 } else { 0 });
    if pop {
        pop_x87(state);
    }
    true
}

fn binary_instruction(
    state: &mut X87State,
    group: u8,
    right: &BinaryValue,
    destination: usize,
    reversed: bool,
    pop: bool,
) -> Result<(), X87Error> {
    if group == 2 || group == 3 {
        compare(state, right, false)?;
        if group == 3 {
            pop_x87(state);
        }
        return Ok(());
    }
    let operation = match group {
        0 => BinaryOperation::Add,
        1 => BinaryOperation::Multiply,
        4 | 5 => BinaryOperation::Subtract,
        _ => BinaryOperation::Divide,
    };
    let left = read_x87_register(state, destination)?;
    let reverse = (group == 5 || group == 7) != reversed;
    let right = right.clone();
    let (left, right) = if reverse {
        (right, left)
    } else {
        (left, right)
    };
    let format = result_format(state)?;
    let mode = Rounding::from_bits((state.control_word >> 10) as u8);
    let mut result = arithmetic(operation, &left, &right, format, mode, NanSelection::X87);
    let mut wrapped = false;
    if (state.control_word & (FLAG_OVERFLOW as u16 | FLAG_UNDERFLOW as u16))
        != (FLAG_OVERFLOW as u16 | FLAG_UNDERFLOW as u16)
    {
        let unlimited = arithmetic(
            operation,
            &left,
            &right,
            BinaryFormat {
                precision: format.precision,
                minimum_exponent: -100_000,
                maximum_exponent: 100_000,
            },
            mode,
            NanSelection::X87,
        );
        if let BinaryValue::Finite {
            coefficient,
            exponent,
            ..
        } = &unlimited.value
        {
            if !coefficient.is_zero() {
                let top_exponent = coefficient.bit_length() as i64 - 1 + *exponent as i64;
                let exception = if top_exponent > format.maximum_exponent as i64 {
                    FLAG_OVERFLOW
                } else if top_exponent < format.minimum_exponent as i64 {
                    FLAG_UNDERFLOW
                } else {
                    0
                };
                if (exception as u16) & !state.control_word != 0 {
                    let new_exponent = exponent
                        + if exception == FLAG_OVERFLOW {
                            -24576
                        } else {
                            24576
                        };
                    if let BinaryValue::Finite {
                        sign, coefficient, ..
                    } = unlimited.value.clone()
                    {
                        result.value = BinaryValue::Finite {
                            sign,
                            coefficient,
                            exponent: new_exponent,
                            denormal: false,
                        };
                    }
                    result.flags |= exception;
                    wrapped = true;
                }
            }
        }
    }
    commit(state, destination, result, wrapped)?;
    if pop {
        pop_x87(state);
    }
    Ok(())
}

fn fast_register(state: &X87State, index: usize) -> f64 {
    let slot = physical(state, index);
    if tag(state, slot) == 3 {
        f64::NAN
    } else {
        extended_to_double(&state.registers, slot)
    }
}

fn rounding_mode(state: &X87State) -> Rounding {
    Rounding::from_bits((state.control_word >> 10) as u8)
}

/// D8 register arithmetic (ST(0) op ST(i)).
fn execute_d8_register(state: &mut X87State, modrm: u8) -> Result<(), X87Error> {
    let group = (modrm >> 3) & 7;
    let index = (modrm & 7) as usize;
    if fast_binary_instruction(state, group, fast_register(state, index), 0, false, false) {
        return Ok(());
    }
    let right = read_x87_register(state, index)?;
    binary_instruction(state, group, &right, 0, false, false)
}

/// DC/DE register arithmetic (reversed; DE pops). Also DE 0xd9 FCOMPP.
fn execute_dc_de_register(state: &mut X87State, opcode: u8, modrm: u8) -> Result<(), X87Error> {
    if opcode == 0xde && modrm == 0xd9 {
        let right = read_x87_register(state, 1)?;
        compare(state, &right, false)?;
        pop_x87(state);
        pop_x87(state);
        return Ok(());
    }
    let group = (modrm >> 3) & 7;
    let index = (modrm & 7) as usize;
    if group == 2 || group == 3 {
        return Err(X87Error::Unsupported);
    }
    let pop = opcode == 0xde;
    if fast_binary_instruction(state, group, fast_register(state, 0), index, true, pop) {
        return Ok(());
    }
    let right = read_x87_register(state, 0)?;
    binary_instruction(state, group, &right, index, true, pop)
}

/// D9 register specials (modrm 0xc0-0xff).
fn execute_d9_register(state: &mut X87State, modrm: u8) -> Result<(), X87Error> {
    let group = (modrm >> 3) & 7;
    let index = (modrm & 7) as usize;
    if group == 0 {
        // FLD ST(i)
        let bits = read_raw_register(state, index)?;
        return push_raw(state, &bits);
    }
    if group == 1 {
        // FXCH ST(i)
        let a = read_raw_register(state, 0)?;
        let b = read_raw_register(state, index)?;
        write_raw_register(state, 0, &b)?;
        return write_raw_register(state, index, &a);
    }
    match modrm {
        0xd0 => Ok(()), // FNOP
        0xe0 => {
            // FCHS: flip sign bit (bit 79).
            let bits = read_raw_register(state, 0)?;
            let sign_bit = BigUint::from_u64(1).shl(79);
            let flipped = if bits.bit(79) {
                bits.sub(&sign_bit)
            } else {
                bits.add(&sign_bit)
            };
            write_raw_register(state, 0, &flipped)
        }
        0xe1 => {
            // FABS: clear sign bit.
            let bits = read_raw_register(state, 0)?;
            let sign_bit = BigUint::from_u64(1).shl(79);
            let cleared = if bits.bit(79) {
                bits.sub(&sign_bit)
            } else {
                bits.clone()
            };
            write_raw_register(state, 0, &cleared)
        }
        0xe4 => {
            // FTST: compare ST(0) with +0.
            let zero = zero(0);
            compare(state, &zero, false)
        }
        0xe5 => {
            // FXAM: classify ST(0) into the status word.
            let empty = tag(state, top(state)) == 3;
            let (bits, sign_bit): (u16, u16) = if empty {
                (0x4100, 0)
            } else {
                let value = read_x87_register(state, 0)?;
                let bits = match &value {
                    BinaryValue::Unsupported { .. } => 0,
                    BinaryValue::Nan { .. } => 0x100,
                    BinaryValue::Infinity { .. } => 0x500,
                    BinaryValue::Finite {
                        coefficient,
                        denormal,
                        ..
                    } if coefficient.is_zero() => 0x4000,
                    BinaryValue::Finite { denormal, .. } if *denormal => 0x4400,
                    BinaryValue::Finite { .. } => 0x400,
                };
                let sign = match value {
                    BinaryValue::Finite { sign, .. }
                    | BinaryValue::Infinity { sign, .. }
                    | BinaryValue::Nan { sign, .. }
                    | BinaryValue::Unsupported { sign, .. } => sign,
                };
                (bits, if sign == 1 { 0x200 } else { 0 })
            };
            state.status_word = (state.status_word & !0x4700) | bits | sign_bit;
            Ok(())
        }
        0xe8 => push_x87(state, &crate::floating::from_integer(1)), // FLD1
        0xee => push_x87(state, &zero(0)),                          // FLDZ
        0xeb => {
            // FLDPI: push pi as 0xc90fdaa22168c234c * 2^-66 (68-bit literal,
            // rounded to 64-bit precision by convertBinary).
            let constant = BinaryValue::Finite {
                sign: 0,
                coefficient: BigUint::from_hex("c90fdaa22168c234c"),
                exponent: -66,
                denormal: false,
            };
            let result = convert_binary(&constant, BINARY80, rounding_mode(state));
            push_x87(state, &result.value)
        }
        0xf6 => {
            // FDECSTP
            let t = top(state);
            set_top(state, (t + 7) & 7);
            state.status_word &= !0x200;
            Ok(())
        }
        0xf7 => {
            // FINCSTP
            let t = top(state);
            set_top(state, (t + 1) & 7);
            state.status_word &= !0x200;
            Ok(())
        }
        0xf3 => {
            // FPATAN: ST(1) = atan(ST(1)/ST(0)), pop.
            let (y, x) = (read_x87_register(state, 1)?, read_x87_register(state, 0)?);
            let result = x87_arctangent(&y, &x, rounding_mode(state));
            commit(state, 1, result, false)?;
            pop_x87(state);
            Ok(())
        }
        0xfa => {
            // FSQRT
            let mode = rounding_mode(state);
            let format = result_format(state)?;
            let value = read_x87_register(state, 0)?;
            let result = square_root(&value, format, mode);
            commit(state, 0, result, false)
        }
        0xfe | 0xff => {
            // FSIN / FCOS with C2 range handling.
            let mode = rounding_mode(state);
            let result = x87_trigonometric(&read_x87_register(state, 0)?, modrm == 0xff, mode);
            match result {
                crate::trigonometric::X87TrigonometricResult::OutOfRange => {
                    state.status_word |= 0x400;
                    Ok(())
                }
                crate::trigonometric::X87TrigonometricResult::Result(result) => {
                    state.status_word &= !0x400;
                    commit(state, 0, result, false)
                }
            }
        }
        0xfc => {
            // FRNDINT
            let mode = rounding_mode(state);
            let value = read_x87_register(state, 0)?;
            let result = round_integral(&value, mode);
            commit(state, 0, result, false)
        }
        0xf0 => {
            // F2XM1
            let mode = rounding_mode(state);
            let value = read_x87_register(state, 0)?;
            let result = x87_two_power_minus_one(&value, mode);
            commit(state, 0, result, false)
        }
        0xf1 | 0xf9 => {
            // FYL2X / FYL2XP1: ST(1) = ST(1) * log2(ST(0) [+1]), pop.
            let mode = rounding_mode(state);
            let (x, y) = (read_x87_register(state, 0)?, read_x87_register(state, 1)?);
            let result = if modrm == 0xf1 {
                x87_log2(&y, &x, mode)
            } else {
                x87_log2_plus_one(&y, &x, mode)
            };
            commit(state, 1, result, false)?;
            pop_x87(state);
            Ok(())
        }
        0xf2 | 0xfb => {
            // FPTAN / FSINCOS with C2 range handling.
            let mode = rounding_mode(state);
            let value = read_x87_register(state, 0)?;
            if modrm == 0xf2 {
                match x87_tangent(&value, mode) {
                    None => {
                        state.status_word |= 0x400;
                        Ok(())
                    }
                    Some(tangent) => {
                        state.status_word &= !0x400;
                        commit(state, 0, tangent, false)?;
                        push_x87(state, &crate::floating::from_integer(1))
                    }
                }
            } else {
                match x87_sine_cosine(&value, mode) {
                    None => {
                        state.status_word |= 0x400;
                        Ok(())
                    }
                    Some(pair) => {
                        state.status_word &= !0x400;
                        commit(state, 0, pair.sine, false)?;
                        push_x87(state, &pair.cosine.value)?;
                        raise(state, pair.cosine.flags, pair.cosine.rounded_up, false)
                    }
                }
            }
        }
        0xf4 => {
            // FXTRACT: ST(0) = exponent, push significand.
            let parts = x87_extract(&read_x87_register(state, 0)?);
            raise(state, parts.flags, false, false)?;
            write_x87_register(state, 0, &parts.exponent)?;
            push_x87(state, &parts.significand)
        }
        0xf5 | 0xf8 => {
            // FPREM1 / FPREM with quotient condition codes.
            let mode = rounding_mode(state);
            let outcome = x87_remainder(
                &read_x87_register(state, 0)?,
                &read_x87_register(state, 1)?,
                modrm == 0xf5,
                mode,
            );
            commit(state, 0, outcome.result, false)?;
            let q = outcome.quotient;
            let bits = if outcome.complete {
                (if (q & 4) != 0 { 0x100 } else { 0 })
                    | (if (q & 2) != 0 { 0x4000 } else { 0 })
                    | (if (q & 1) != 0 { 0x200 } else { 0 })
            } else {
                0x400
            };
            state.status_word = (state.status_word & !0x4700) | bits;
            Ok(())
        }
        0xfd => {
            // FSCALE: ST(0) = ST(0) * 2^trunc(ST(1)).
            let mode = rounding_mode(state);
            let result = x87_scale(
                &read_x87_register(state, 0)?,
                &read_x87_register(state, 1)?,
                mode,
            );
            commit(state, 0, result, false)
        }
        _ => Err(X87Error::Unsupported),
    }
}

/// DD register forms (FFREE/FST/FSTP/FUCOM/FCOM).
fn execute_dd_register(state: &mut X87State, modrm: u8) -> Result<(), X87Error> {
    let group = (modrm >> 3) & 7;
    let index = (modrm & 7) as usize;
    match group {
        0 => {
            set_tag(state, physical(state, index), 3);
            Ok(())
        }
        2 | 3 => {
            let bits = read_raw_register(state, 0)?;
            write_raw_register(state, index, &bits)?;
            if group == 3 {
                pop_x87(state);
            }
            Ok(())
        }
        4 | 5 => {
            let right = read_x87_register(state, index)?;
            compare(state, &right, true)?;
            if group == 5 {
                pop_x87(state);
            }
            Ok(())
        }
        _ => Err(X87Error::Unsupported),
    }
}

/// Register-operand x87 dispatch (see `execute_x87_memory` for memory
/// operands). `Ok` and `Err(DeferredException)` both map to TS "executed";
/// `Err(UnsupportedPrecisionControl)`/`Err(Unsupported)` map to "unsupported";
/// `Err(PendingException)` maps to `NumericFault(16)`; `Err(MemoryFault)` is
/// unreachable here (register operands do not touch memory).
pub fn execute_x87_register(
    state: &mut X87State,
    opcode: u8,
    modrm: u8,
    instruction_pointer: u64,
    cs_selector: u16,
    flags: &mut X87Flags,
) -> Result<(), X87Error> {
    // TS order: pending check first (DB E2/E3 are noWait; FWAIT is not).
    if !(opcode == 0xdb && (modrm == 0xe2 || modrm == 0xe3))
        && (state.status_word & !state.control_word & 63) != 0
    {
        return Err(X87Error::PendingException);
    }
    if opcode == 0x9b {
        return Ok(()); // FWAIT
    }
    if opcode == 0xdb && modrm == 0xe2 {
        state.status_word &= 0x7f00; // FCLEX
        return Ok(());
    }
    if opcode == 0xdb && modrm == 0xe3 {
        initialize_x87(state); // FINIT
        return Ok(());
    }
    state.last_opcode = (((opcode & 7) as u16) << 8) | modrm as u16;
    state.instruction_pointer = instruction_pointer;
    state.instruction_selector = cs_selector;
    let group = (modrm >> 3) & 7;
    match opcode {
        0xd8 => execute_d8_register(state, modrm),
        0xdc | 0xde => execute_dc_de_register(state, opcode, modrm),
        0xd9 => execute_d9_register(state, modrm),
        0xdd => execute_dd_register(state, modrm),
        0xda if modrm == 0xe9 => {
            // FUCOMP3: compare ST(1), pop twice.
            let right = read_x87_register(state, 1)?;
            compare(state, &right, true)?;
            pop_x87(state);
            pop_x87(state);
            Ok(())
        }
        0xdb | 0xdf if group == 5 || group == 6 => {
            // FUCOMI/FCOMI: compare ST(0) with ST(i), writing EFLAGS.
            let index = (modrm & 7) as usize;
            let right = read_x87_register(state, index)?;
            compare_integer_flags(state, &right, group == 5, flags)?;
            if opcode == 0xdf {
                pop_x87(state);
            }
            Ok(())
        }
        0xda | 0xdb if group <= 3 => {
            // FCMOVcc: conditional move from ST(i) to ST(0) by EFLAGS.
            let condition = match group {
                0 => flags.carry,
                1 => flags.zero,
                2 => flags.carry || flags.zero,
                _ => flags.parity,
            };
            let index = (modrm & 7) as usize;
            let source = read_x87_register(state, index)?;
            read_x87_register(state, 0)?;
            if condition == (opcode == 0xda) {
                write_x87_register(state, 0, &source)?;
            }
            Ok(())
        }
        _ => Err(X87Error::Unsupported),
    }
}

/// FNSTSW AX companion (DF E0): the status word, for the driver to store into
/// AX. TS handles it before the dispatch bookkeeping, so nothing else changes.
pub fn fnstsw_ax(state: &X87State) -> u16 {
    state.status_word
}

/// Memory-operand instruction fields (`NumericInstruction` subset).
#[derive(Debug, Clone, Copy)]
pub struct X87MemoryInstruction {
    pub opcode: u8,
    pub modrm: u8,
    pub address: u64,
    pub operand_bits: u32,
    pub instruction_pointer: u64,
    pub cs_selector: u16,
    pub ds_selector: u16,
}

/// Memory-operand x87 dispatch (see `execute_x87_register` for the register
/// half). `operand_bits` is 16 or 32 (environment size). Status mapping is
/// the same as `execute_x87_register`, plus `Err(MemoryFault)` on unmapped
/// ranges (TS: `GuestMemoryFault` propagates to the driver).
pub fn execute_x87_memory(
    state: &mut X87State,
    instruction: X87MemoryInstruction,
    memory: &mut impl X87Memory,
) -> Result<(), X87Error> {
    let X87MemoryInstruction {
        opcode,
        modrm,
        address,
        operand_bits,
        instruction_pointer,
        cs_selector,
        ds_selector,
    } = instruction;
    // TS order: pending check first (DB E2/E3 are noWait; FWAIT is not).
    if !(opcode == 0xdb && (modrm == 0xe2 || modrm == 0xe3))
        && (state.status_word & !state.control_word & 63) != 0
    {
        return Err(X87Error::PendingException);
    }
    if opcode == 0x9b {
        return Ok(()); // FWAIT
    }
    let group = (modrm >> 3) & 7;
    let control_memory = (opcode == 0xd9 || opcode == 0xdd) && group >= 4;
    if !control_memory {
        state.last_opcode = (((opcode & 7) as u16) << 8) | modrm as u16;
        state.instruction_pointer = instruction_pointer;
        state.instruction_selector = cs_selector;
    }
    if (opcode == 0xd9 || opcode == 0xdd) && (group == 4 || group == 6) {
        let size = if operand_bits == 16 { 14 } else { 28 };
        if group == 4 {
            // FLDENV / FRSTOR: restore environment (+ register stack for DD).
            let bytes = memory.copy(address, size + if opcode == 0xdd { 80 } else { 0 })?;
            restore_environment(state, &bytes[..size], operand_bits)?;
            if opcode == 0xdd {
                for index in 0..8 {
                    let slot = physical(state, index) * 10;
                    state.registers[slot..slot + 10]
                        .copy_from_slice(&bytes[size + index * 10..size + index * 10 + 10]);
                }
            }
        } else {
            // FNSTENV / FNSAVE: save environment (+ register stack for DD).
            let mut bytes = vec![0u8; size + if opcode == 0xdd { 80 } else { 0 }];
            bytes[..size].copy_from_slice(&environment_bytes(state, operand_bits));
            if opcode == 0xdd {
                for index in 0..8 {
                    let slot = physical(state, index) * 10;
                    bytes[size + index * 10..size + index * 10 + 10]
                        .copy_from_slice(&state.registers[slot..slot + 10]);
                }
            }
            memory.write(address, &bytes)?;
            if opcode == 0xdd {
                initialize_x87(state);
            } else {
                state.control_word |= 63;
            }
        }
        return Ok(());
    }
    if opcode == 0xd9 && group == 5 {
        // FLDCW: load the control word.
        let bytes = memory.copy(address, 2)?;
        state.control_word = u16::from_le_bytes([bytes[0], bytes[1]]);
        if (state.status_word & !state.control_word & 63) != 0 {
            state.status_word |= 0x8080;
        } else {
            state.status_word &= !0x8080;
        }
        return Ok(());
    }
    if (opcode == 0xd9 || opcode == 0xdd) && group == 7 {
        // FNSTCW / FNSTSW: store the control/status word.
        let word = if opcode == 0xd9 {
            state.control_word
        } else {
            state.status_word
        };
        memory.write(address, &word.to_le_bytes())?;
        return Ok(());
    }
    state.data_pointer = address;
    state.data_selector = ds_selector;
    if opcode == 0xd8 || opcode == 0xdc {
        let size = if opcode == 0xd8 { 4 } else { 8 };
        let mut operand = [0u8; 8];
        memory.copy_into(address, &mut operand[..size])?;
        let (right, width) = if opcode == 0xd8 {
            (
                f32::from_le_bytes(operand[..4].try_into().unwrap()) as f64,
                32,
            )
        } else {
            (f64::from_le_bytes(operand), 64)
        };
        if fast_binary_instruction(state, group, right, 0, false, false) {
            return Ok(());
        }
        let value = decode_binary(&read_bits(&operand[..size]), width);
        return binary_instruction(state, group, &value, 0, false, false);
    }
    if opcode == 0xda || opcode == 0xde {
        let bytes = memory.copy(address, if opcode == 0xda { 4 } else { 2 })?;
        let value = if opcode == 0xda {
            i32::from_le_bytes(bytes[..4].try_into().unwrap()) as i128
        } else {
            i16::from_le_bytes(bytes[..2].try_into().unwrap()) as i128
        };
        let right = crate::floating::from_integer(value);
        return binary_instruction(state, group, &right, 0, false, false);
    }
    let real_width = match opcode {
        0xd9 => 32,
        0xdd => 64,
        _ => 80,
    };
    let integer_width = match opcode {
        0xdb => 32,
        0xdf if group == 5 || group == 7 => 64,
        _ => 16,
    };
    let real = opcode == 0xd9 || opcode == 0xdd || (opcode == 0xdb && (group == 5 || group == 7));
    let load = group == 0 || (group == 5 && (opcode == 0xdb || opcode == 0xdf));
    let store = group == 2
        || group == 3
        || group == 7
        || (group == 1 && (opcode == 0xdb || opcode == 0xdd || opcode == 0xdf));
    if !load && !store {
        return Err(X87Error::Unsupported);
    }
    if load {
        if real_width == 80 && real {
            let bits = read_bits(&memory.copy(address, 10)?);
            return push_raw(state, &bits);
        }
        let value = if real {
            let bytes = memory.copy(address, (real_width / 8) as usize)?;
            decode_binary(&read_bits(&bytes), real_width)
        } else {
            let bytes = memory.copy(address, (integer_width / 8) as usize)?;
            let bits = read_bits(&bytes);
            let signed = match integer_width {
                16 => (bits.low_u64() as u16) as i16 as i128,
                32 => (bits.low_u64() as u32) as i32 as i128,
                _ => bits.low_u64() as i64 as i128,
            };
            crate::floating::from_integer(signed)
        };
        let result = convert_binary(&value, BINARY80, rounding_mode(state));
        let denormal_source = matches!(value, BinaryValue::Finite { denormal: true, .. }) as u8
            * FLAG_DENORMAL_OPERAND;
        raise(
            state,
            result.flags | denormal_source,
            result.rounded_up,
            false,
        )?;
        push_x87(state, &result.value)
    } else {
        let value = read_x87_register(state, 0)?;
        if real && group != 1 {
            let (result_value, result_flags, result_up, raw) = if real_width == 80 {
                let raw = read_raw_register(state, 0)?;
                (value.clone(), 0u8, false, Some(raw))
            } else {
                let format = match real_width {
                    32 => BINARY32,
                    _ => BINARY64,
                };
                let result = convert_binary(&value, format, rounding_mode(state));
                let raw = None;
                (result.value.clone(), result.flags, result.rounded_up, raw)
            };
            let tiny = matches!(result_value, BinaryValue::Finite { denormal: true, .. });
            let range_exception = (result_flags & FLAG_OVERFLOW)
                | if tiny || (result_flags & FLAG_UNDERFLOW) != 0 {
                    FLAG_UNDERFLOW
                } else {
                    0
                };
            if (range_exception as u16) & !state.control_word != 0 {
                raise(state, range_exception, false, false)?;
            }
            raise(state, result_flags, result_up, false)?;
            let bytes = match raw {
                Some(raw) => write_bits(&raw, (real_width / 8) as usize),
                None => write_bits(
                    &encode_binary(&result_value, real_width),
                    (real_width / 8) as usize,
                ),
            };
            memory.write(address, &bytes)?;
        } else {
            let width = if opcode == 0xdd && group == 1 {
                64
            } else {
                integer_width
            };
            let mode = if group == 1 {
                Rounding::Zero
            } else {
                rounding_mode(state)
            };
            let (value, flags, up) = integer_conversion(&value, width, mode);
            raise(state, flags, up, false)?;
            // TS: `BigInt.asUintN(width, value)` — Euclidean modulo into range.
            let modulus = 1i128 << width;
            let unsigned = ((value % modulus) + modulus) % modulus;
            memory.write(
                address,
                &write_bits(&BigUint::from_u128(unsigned as u128), (width / 8) as usize),
            )?;
        }
        if group == 1 || group == 3 || group == 7 {
            pop_x87(state);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::floating::{decode_binary, read_bits};
    use crate::memory::GuestMemory;
    use crate::x87::{initialize_x87, push_x87};

    fn unhex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    fn pool(name: &str) -> BinaryValue {
        match name {
            "one" => decode_binary(&read_bits(&unhex("0000000000000080FF3F")), 80),
            "two" => decode_binary(&read_bits(&unhex("00000000000000800040")), 80),
            "ten" => decode_binary(&read_bits(&unhex("00000000000000A00240")), 80),
            "half" => decode_binary(&read_bits(&unhex("0000000000000080FE3F")), 80),
            "three" => decode_binary(&read_bits(&unhex("00000000000000C00040")), 80),
            "negOne" => decode_binary(&read_bits(&unhex("0000000000000080FFBF")), 80),
            "denormalMin" => decode_binary(&read_bits(&unhex("01000000000000000000")), 80),
            "zeroPos" => decode_binary(&read_bits(&unhex("00000000000000000000")), 80),
            "infPos" => decode_binary(&read_bits(&unhex("0000000000000080FF7F")), 80),
            other => panic!("unknown pool name {other}"),
        }
    }

    fn initial_stack(names: &[&str]) -> X87State {
        let mut state = X87State::default();
        initialize_x87(&mut state);
        for name in names {
            push_x87(&mut state, &pool(name)).unwrap();
        }
        state
    }

    fn stack(names: &str) -> X87State {
        let values: Vec<&str> = match names {
            "empty" => vec![],
            "one" => vec!["one"],
            "zero" => vec!["zeroPos"],
            "negOne" => vec!["negOne"],
            "halfTwo" => vec!["two", "half"],
            "tenThree" => vec!["three", "ten"],
            "bigTiny" => vec!["denormalMin", "ten"],
            "inf" => vec!["infPos"],
            "oneOne" => vec!["one", "one"],
            "threeOne" => vec!["one", "three"],
            "eight" => vec!["one", "one", "one", "one", "one", "one", "one", "one"],
            other => panic!("unknown stack {other}"),
        };
        initial_stack(&values)
    }

    include!("x87_dispatch_goldens.rs");

    #[test]
    fn dispatch_matches_oracle() {
        for case in dispatch_cases() {
            let mut state = stack(case.stack);
            let mut flags = case.init_flags;
            let mut memory = GuestMemory::new(256);
            for (offset, bytes) in &case.init_memory {
                memory.write_bytes(*offset, bytes).unwrap();
            }
            let result = match case.address {
                Some(address) => execute_x87_memory(
                    &mut state,
                    X87MemoryInstruction {
                        opcode: case.opcode,
                        modrm: case.modrm,
                        address,
                        operand_bits: case.operand_bits,
                        instruction_pointer: 0x1234,
                        cs_selector: 0x43,
                        ds_selector: 0x2b,
                    },
                    &mut memory,
                ),
                None => execute_x87_register(
                    &mut state,
                    case.opcode,
                    case.modrm,
                    0x1234,
                    0x43,
                    &mut flags,
                ),
            };
            let (unsupported, fault) = match case.kind {
                "unsupported" => (true, false),
                "memory-fault" => (false, true),
                _ => (false, false),
            };
            // DF E0 (FNSTSW) runs through the companion, not the entry; the
            // oracle recorded kind "executed" for it with ax = status word.
            if case.opcode == 0xdf && case.modrm == 0xe0 {
                assert_eq!(
                    fnstsw_ax(&state),
                    case.ax.unwrap(),
                    "{} fnstsw ax",
                    case.stack
                );
                assert_eq!(
                    state.status_word, case.status_word,
                    "{} fnstsw status",
                    case.stack
                );
                continue;
            }
            assert_eq!(
                matches!(
                    result,
                    Err(X87Error::Unsupported) | Err(X87Error::UnsupportedPrecisionControl)
                ),
                unsupported,
                "{} opcode {:#x} modrm {:#x} unsupported (result {result:?})",
                case.stack,
                case.opcode,
                case.modrm
            );
            assert_eq!(
                matches!(result, Err(X87Error::MemoryFault(_))),
                fault,
                "{} opcode {:#x} modrm {:#x} fault (result {result:?})",
                case.stack,
                case.opcode,
                case.modrm
            );
            assert!(
                unsupported || fault || matches!(result, Ok(()) | Err(X87Error::DeferredException)),
                "{} opcode {:#x} modrm {:#x} result {result:?}",
                case.stack,
                case.opcode,
                case.modrm
            );
            if unsupported || fault {
                continue;
            }
            assert_eq!(
                state.registers, case.registers,
                "{} opcode {:#x} modrm {:#x} registers",
                case.stack, case.opcode, case.modrm
            );
            assert_eq!(
                state.status_word, case.status_word,
                "{} opcode {:#x} modrm {:#x} status",
                case.stack, case.opcode, case.modrm
            );
            assert_eq!(
                state.tag_word, case.tag_word,
                "{} opcode {:#x} modrm {:#x} tags",
                case.stack, case.opcode, case.modrm
            );
            assert_eq!(
                state.control_word, case.control_word,
                "{} opcode {:#x} modrm {:#x} control",
                case.stack, case.opcode, case.modrm
            );
            assert_eq!(
                state.last_opcode, case.last_opcode,
                "{} opcode {:#x} modrm {:#x} last",
                case.stack, case.opcode, case.modrm
            );
            assert_eq!(
                state.instruction_pointer, case.instruction_pointer,
                "{} opcode {:#x} modrm {:#x} ip",
                case.stack, case.opcode, case.modrm
            );
            assert_eq!(
                state.data_pointer, case.data_pointer,
                "{} opcode {:#x} modrm {:#x} dp",
                case.stack, case.opcode, case.modrm
            );
            assert_eq!(
                state.instruction_selector, case.instruction_selector,
                "{} opcode {:#x} modrm {:#x} cs",
                case.stack, case.opcode, case.modrm
            );
            assert_eq!(
                state.data_selector, case.data_selector,
                "{} opcode {:#x} modrm {:#x} ds",
                case.stack, case.opcode, case.modrm
            );
            assert_eq!(
                memory.copy_bytes(0, 256).unwrap(),
                case.memory,
                "{} opcode {:#x} modrm {:#x} memory",
                case.stack,
                case.opcode,
                case.modrm
            );
            assert_eq!(
                flags, case.flags,
                "{} opcode {:#x} modrm {:#x} flags",
                case.stack, case.opcode, case.modrm
            );
            if let Some(ax) = case.ax {
                assert_eq!(
                    fnstsw_ax(&state),
                    ax,
                    "{} opcode {:#x} modrm {:#x} ax",
                    case.stack,
                    case.opcode,
                    case.modrm
                );
            }
        }
    }
}
