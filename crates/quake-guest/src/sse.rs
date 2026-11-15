// SPDX-License-Identifier: GPL-2.0-or-later
//! SSE secondary-opcode execution.
//! Port of `src/guest/floating-point/sse.ts` (`executeSse`): packed
//! single/double arithmetic, MIN/MAX/CMP, conversions, packed integer
//! ALU, shuffles, moves, and MXCSR access. Raw moves and logic forms
//! delegate to `raw_sse`; x87 stays in `x87_dispatch`.

use quake_foundation::biguint::BigUint;

use crate::fast_arithmetic::fast_arithmetic;
use crate::floating::{
    arithmetic, compare_binary, convert_binary, decode_binary, decode_binary32, encode_binary,
    from_integer, integer_conversion, read_bits, square_root, write_bits, zero, BinaryFormat,
    BinaryOrdering, BinaryResult, BinaryValue, NanSelection, Rounding, BINARY32, BINARY64,
    BINARY80, FLAG_DENORMAL_OPERAND, FLAG_INVALID, FLAG_PRECISION, FLAG_UNDERFLOW,
};
use crate::guest_regs::{IntegerRegisterFile, Register};
use crate::raw_sse::{execute_raw_sse, prepare_raw_sse, SseOperand, SseOutcome, SsePrefix};
use crate::x87::{X87Error, X87Memory};
use crate::x87_dispatch::X87Flags;

/// SSE instruction shell: the 0F secondary opcode plus decoded fields.
/// `prefix` maps `none`/`66`/`f2`/`f3`; `operand_bits` is 32 or 64.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SseInstruction {
    pub opcode: u8,
    pub prefix: SsePrefix,
    pub register_index: u8,
    pub operand: Option<SseOperand>,
    pub operand_bits: u8,
    pub immediate: Option<u8>,
    pub modrm: Option<u8>,
}

/// SIMD machine state (`NumericExecutionContext.state.simd`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseState {
    pub xmm: [u8; 256],
    pub mxcsr: u32,
    pub mxcsr_mask: u32,
    pub flags: X87Flags,
}

impl Default for SseState {
    fn default() -> Self {
        SseState {
            xmm: [0; 256],
            mxcsr: 0x1f80,
            mxcsr_mask: 0xffff,
            flags: X87Flags::default(),
        }
    }
}

/// Execution context (`NumericExecutionContext`).
pub struct SseContext<'a> {
    pub instruction: SseInstruction,
    pub state: &'a mut SseState,
    pub registers: &'a mut IntegerRegisterFile,
    pub memory: &'a mut dyn X87Memory,
}

enum SseFault {
    Unsupported(String),
    Exception { vector: u8, detail: &'static str },
}

type SseResult = Result<(), SseFault>;

fn unsupported(message: &str) -> SseFault {
    SseFault::Unsupported(message.to_string())
}

fn general_register(index: u8) -> Result<Register, SseFault> {
    match index {
        0 => Ok(Register::Rax),
        1 => Ok(Register::Rcx),
        2 => Ok(Register::Rdx),
        3 => Ok(Register::Rbx),
        4 => Ok(Register::Rsp),
        5 => Ok(Register::Rbp),
        6 => Ok(Register::Rsi),
        7 => Ok(Register::Rdi),
        8 => Ok(Register::R8),
        9 => Ok(Register::R9),
        10 => Ok(Register::R10),
        11 => Ok(Register::R11),
        12 => Ok(Register::R12),
        13 => Ok(Register::R13),
        14 => Ok(Register::R14),
        15 => Ok(Register::R15),
        _ => Err(unsupported("Invalid general register index")),
    }
}

fn xmm_register(state: &SseState, index: u8) -> Result<[u8; 16], SseFault> {
    if index >= 16 {
        return Err(unsupported("Invalid XMM register index"));
    }
    let start = index as usize * 16;
    let mut out = [0u8; 16];
    out.copy_from_slice(&state.xmm[start..start + 16]);
    Ok(out)
}

fn place_xmm(state: &mut SseState, index: u8, bytes: &[u8; 16]) -> Result<(), SseFault> {
    if index >= 16 {
        return Err(unsupported("Invalid XMM register index"));
    }
    let start = index as usize * 16;
    state.xmm[start..start + 16].copy_from_slice(bytes);
    Ok(())
}

fn operand(context: &SseContext) -> Result<SseOperand, SseFault> {
    context
        .instruction
        .operand
        .ok_or_else(|| unsupported("SSE instruction requires an operand"))
}

fn aligned(context: &SseContext) -> Result<(), SseFault> {
    if let SseOperand::Memory(address) = operand(context)? {
        if address % 16 != 0 {
            return Err(SseFault::Exception {
                vector: 13,
                detail: "Unaligned 16-byte SIMD operand",
            });
        }
    }
    Ok(())
}

/// `load`: operand bytes, 16-byte aligned when `require_aligned`.
fn load(context: &SseContext, byte_length: usize) -> Result<Vec<u8>, SseError> {
    let source = operand(context).map_err(SseError::Fault)?;
    if byte_length == 16 {
        aligned(context).map_err(SseError::Fault)?;
    }
    match source {
        SseOperand::Register(index) => {
            let register = xmm_register(context.state, index).map_err(SseError::Fault)?;
            Ok(register[..byte_length].to_vec())
        }
        SseOperand::Memory(address) => context.memory.copy(address, byte_length).map_err(SseError::Memory),
    }
}

/// `signal`: MXCSR flags, faulting on unmasked exceptions.
fn signal(state: &mut SseState, flags: u8) -> Result<(), SseFault> {
    state.mxcsr |= flags as u32;
    if (flags as u32 & !(state.mxcsr >> 7) & 63) != 0 {
        return Err(SseFault::Exception {
            vector: 19,
            detail: "Unmasked SIMD floating-point exception",
        });
    }
    Ok(())
}

fn format_for(width: u32) -> BinaryFormat {
    match width {
        32 => BINARY32,
        64 => BINARY64,
        _ => BINARY80,
    }
}

/// `sourceValue`.
fn source_value(context: &SseContext, bytes: &[u8], width: u32, offset: usize) -> BinaryValue {
    let value = if width == 32 {
        decode_binary32(u32::from_le_bytes([
            bytes.get(offset).copied().unwrap_or(0),
            bytes.get(offset + 1).copied().unwrap_or(0),
            bytes.get(offset + 2).copied().unwrap_or(0),
            bytes.get(offset + 3).copied().unwrap_or(0),
        ]))
    } else {
        let mut raw = BigUint::zero();
        for index in 0..8 {
            raw = raw
                .shl(8)
                .add(&BigUint::from_u64(bytes.get(offset + index).copied().unwrap_or(0) as u64));
        }
        decode_binary(&raw, 64)
    };
    if let BinaryValue::Finite { sign, denormal, .. } = &value {
        if *denormal && (context.state.mxcsr & 64) != 0 {
            return zero(*sign);
        }
    }
    value
}

/// `finish`: denormal-underflow flush under FTZ/DAZ.
fn finish(context: &SseContext, result: BinaryResult) -> BinaryResult {
    let flush = (context.state.mxcsr & 0x8000) != 0 && (context.state.mxcsr & 0x800) != 0;
    if flush {
        if let BinaryValue::Finite { sign, denormal, .. } = &result.value {
            if *denormal && (result.flags & FLAG_UNDERFLOW) != 0 {
                return BinaryResult {
                    value: zero(*sign),
                    flags: result.flags | FLAG_UNDERFLOW | FLAG_PRECISION,
                    rounded_up: false,
                };
            }
        }
    }
    result
}

/// `lane`.
fn lane(bytes: &[u8], index: usize, width: u32) -> BigUint {
    let offset = index * (width as usize) / 8;
    read_bits(&bytes[offset..offset + (width as usize) / 8])
}

/// `setLane`.
fn set_lane(bytes: &mut [u8], index: usize, width: u32, value: &BigUint) {
    let offset = index * (width as usize) / 8;
    let encoded = write_bits(value, (width as usize) / 8);
    bytes[offset..offset + encoded.len()].copy_from_slice(&encoded);
}

/// `integerSource`.
fn integer_source(context: &SseContext, width: u32) -> Result<i64, SseError> {
    let source = operand(context).map_err(SseError::Fault)?;
    match source {
        SseOperand::Register(index) => {
            let register = general_register(index).map_err(SseError::Fault)?;
            let value = context
                .registers
                .read(register, width as u8, false)
                .map_err(|error| SseError::Fault(unsupported(&error.to_string())))?;
            Ok(value as i64)
        }
        SseOperand::Memory(address) => {
            let bytes = context
                .memory
                .copy(address, (width / 8) as usize)
                .map_err(SseError::Memory)?;
            let raw = read_bits(&bytes).low_u64();
            if width == 32 {
                Ok(raw as u32 as i32 as i64)
            } else {
                Ok(raw as i64)
            }
        }
    }
}

enum SseError {
    Fault(SseFault),
    Memory(X87Error),
}

fn normal32(value: f64) -> bool {
    value.is_finite() && (value == 0.0 || value.abs() >= 1.175_494_350_822_287_5e-38)
}

impl From<SseFault> for SseError {
    fn from(fault: SseFault) -> Self {
        SseError::Fault(fault)
    }
}

/// `fastBinary`: ADD/SUB/MUL/DIV through the error-free fast path.
fn fast_binary(
    context: &mut SseContext,
    opcode: u8,
    scalar: bool,
    width: u32,
    destination: &mut [u8; 16],
) -> bool {
    if ((context.state.mxcsr >> 13) & 3) != 0 {
        return false;
    }
    let bytes = (width / 8) as usize;
    let lane_count = if scalar { 1 } else { 16 / bytes };
    let source = match operand(context) {
        Ok(source) => source,
        Err(_) => return false,
    };
    let right: [u8; 16] = match source {
        SseOperand::Register(index) => match xmm_register(context.state, index) {
            Ok(register) => register,
            Err(_) => return false,
        },
        SseOperand::Memory(address) => {
            if !scalar && aligned(context).is_err() {
                return false;
            }
            let mut buffer = [0u8; 16];
            let length = if scalar { bytes } else { 16 };
            if context.memory.copy_into(address, &mut buffer[..length]).is_err() {
                return false;
            }
            buffer
        }
    };
    let operation: u32 = match opcode {
        0x58 => 0,
        0x59 => 1,
        0x5c => 2,
        _ => 3,
    };
    let read_lane = |buffer: &[u8; 16], index: usize| -> f64 {
        let offset = index * bytes;
        if width == 32 {
            f32::from_le_bytes([
                buffer[offset], buffer[offset + 1], buffer[offset + 2], buffer[offset + 3],
            ]) as f64
        } else {
            f64::from_le_bytes([
                buffer[offset], buffer[offset + 1], buffer[offset + 2], buffer[offset + 3],
                buffer[offset + 4], buffer[offset + 5], buffer[offset + 6], buffer[offset + 7],
            ])
        }
    };
    let mut results = [0.0f64; 4];
    let mut flags = 0u8;
    for index in 0..lane_count {
        let a = read_lane(destination, index);
        let b = read_lane(&right, index);
        if width == 32 && (!normal32(a) || !normal32(b)) {
            return false;
        }
        let Some(computed) = fast_arithmetic(operation, a, b) else {
            return false;
        };
        let mut result = computed.value;
        let mut exact = computed.error == 0.0;
        if width == 32 {
            let rounded = (result as f32) as f64;
            exact = exact && rounded == result;
            result = rounded;
            if !normal32(result) || (result == 0.0 && a != 0.0 && b != 0.0 && operation != 0 && operation != 2) {
                return false;
            }
            if result == 0.0 && (operation == 0 || operation == 2) && !exact {
                return false;
            }
        }
        if !exact {
            flags |= FLAG_PRECISION;
        }
        results[index] = result;
    }
    if signal(context.state, flags).is_err() {
        return false;
    }
    for index in 0..lane_count {
        if width == 32 {
            (results[index] as f32).to_le_bytes().iter().enumerate().for_each(|(i, byte)| {
                destination[index * 4 + i] = *byte;
            });
        } else {
            results[index].to_le_bytes().iter().enumerate().for_each(|(i, byte)| {
                destination[index * 8 + i] = *byte;
            });
        }
    }
    true
}

/// `floating`: packed/scalar SQRT, MIN, MAX, CMP, ADD, MUL, SUB, DIV.
fn floating(context: &mut SseContext, opcode: u8) -> Result<(), SseError> {
    let (prefix, immediate, register_index) = (
        context.instruction.prefix,
        context.instruction.immediate,
        context.instruction.register_index,
    );
    let scalar = prefix == SsePrefix::RepNe || prefix == SsePrefix::Rep;
    let width: u32 = if prefix == SsePrefix::OperandSize || prefix == SsePrefix::RepNe { 64 } else { 32 };
    let count = if scalar { 1 } else { (128 / width) as usize };
    let mut destination = xmm_register(context.state, register_index)?;
    if (opcode == 0x58 || opcode == 0x59 || opcode == 0x5c || opcode == 0x5e)
        && fast_binary(context, opcode, scalar, width, &mut destination)
    {
        place_xmm(context.state, register_index, &destination)?;
        return Ok(());
    }
    let left_bytes = destination;
    let right_bytes = load(context, if scalar { (width / 8) as usize } else { 16 })?;
    let mut output = destination;
    let mode = Rounding::from_bits(((context.state.mxcsr >> 13) & 3) as u8);
    let mut flags = 0u8;
    for index in 0..count {
        let left = source_value(context, &left_bytes, width, index * (width as usize) / 8);
        let right = source_value(context, &right_bytes, width, index * (width as usize) / 8);
        let result: BinaryResult;
        if opcode == 0x51 {
            result = square_root(&right, format_for(width), mode);
        } else if opcode == 0x5d || opcode == 0x5f {
            let comparison = compare_binary(&left, &right);
            let selected = match comparison {
                BinaryOrdering::Unordered | BinaryOrdering::Equal => right.clone(),
                BinaryOrdering::Less => {
                    if opcode == 0x5d {
                        left.clone()
                    } else {
                        right.clone()
                    }
                }
                BinaryOrdering::Greater => {
                    if opcode == 0x5f {
                        left.clone()
                    } else {
                        right.clone()
                    }
                }
            };
            let signaling = matches!(&left, BinaryValue::Nan { signaling: true, .. })
                || matches!(&right, BinaryValue::Nan { signaling: true, .. });
            let denormal =
                matches!(&left, BinaryValue::Finite { denormal: true, .. })
                    || matches!(&right, BinaryValue::Finite { denormal: true, .. });
            result = BinaryResult {
                value: selected,
                flags: if signaling {
                    FLAG_INVALID
                } else if denormal {
                    FLAG_DENORMAL_OPERAND
                } else {
                    0
                },
                rounded_up: false,
            };
        } else if opcode == 0xc2 {
            let Some(immediate) = immediate else {
                return Err(SseError::Fault(unsupported("CMP requires an immediate predicate")));
            };
            let predicate = immediate & 7;
            let comparison = compare_binary(&left, &right);
            let unordered = comparison == BinaryOrdering::Unordered;
            let less = comparison == BinaryOrdering::Less;
            let equal = comparison == BinaryOrdering::Equal;
            let yes = match predicate {
                0 => equal,
                1 => less,
                2 => less || equal,
                3 => unordered,
                4 => !equal,
                5 => !less,
                6 => !(less || equal),
                _ => !unordered,
            };
            let signaling_predicate = matches!(predicate, 1 | 2 | 5 | 6);
            let signaling = matches!(&left, BinaryValue::Nan { signaling: true, .. })
                || matches!(&right, BinaryValue::Nan { signaling: true, .. });
            if (matches!(&left, BinaryValue::Nan { .. }) && (signaling || signaling_predicate))
                || (matches!(&right, BinaryValue::Nan { .. }) && (signaling || signaling_predicate))
            {
                flags |= FLAG_INVALID;
            } else if matches!(&left, BinaryValue::Finite { denormal: true, .. })
                || matches!(&right, BinaryValue::Finite { denormal: true, .. })
            {
                flags |= FLAG_DENORMAL_OPERAND;
            }
            set_lane(
                &mut output,
                index,
                width,
                &if yes {
                    BigUint::from_u64(u64::MAX)
                } else {
                    BigUint::zero()
                },
            );
            continue;
        } else {
            let operation = match opcode {
                0x58 => crate::floating::BinaryOperation::Add,
                0x59 => crate::floating::BinaryOperation::Multiply,
                0x5c => crate::floating::BinaryOperation::Subtract,
                _ => crate::floating::BinaryOperation::Divide,
            };
            result = arithmetic(operation, &left, &right, format_for(width), mode, NanSelection::Sse);
        }
        let result = finish(context, result);
        flags |= result.flags;
        set_lane(&mut output, index, width, &encode_binary(&result.value, width));
    }
    signal(context.state, flags)?;
    place_xmm(context.state, register_index, &output)?;
    Ok(())
}

/// `conversions`: CVT* integer/float conversions (2A/2C/2D/5A/5B/E6).
fn conversions(context: &mut SseContext, opcode: u8) -> Result<(), SseError> {
    let instruction = &context.instruction;
    let mut destination = xmm_register(context.state, instruction.register_index)?;
    let mode = Rounding::from_bits(((context.state.mxcsr >> 13) & 3) as u8);
    if opcode == 0x2a {
        if instruction.prefix != SsePrefix::RepNe && instruction.prefix != SsePrefix::Rep {
            return Err(SseError::Fault(unsupported("MMX integer conversion is unsupported")));
        }
        let width: u32 = if instruction.prefix == SsePrefix::RepNe { 64 } else { 32 };
        let source_width: u32 = if instruction.operand_bits == 64 { 64 } else { 32 };
        let value = integer_source(context, source_width)?;
        let result = finish(context, convert_binary(&from_integer(value as i128), format_for(width), mode));
        signal(context.state, result.flags)?;
        set_lane(&mut destination, 0, width, &encode_binary(&result.value, width));
        place_xmm(context.state, instruction.register_index, &destination)?;
        return Ok(());
    }
    if opcode == 0x2c || opcode == 0x2d {
        if instruction.prefix != SsePrefix::RepNe && instruction.prefix != SsePrefix::Rep {
            return Err(SseError::Fault(unsupported("MMX float conversion is unsupported")));
        }
        let width: u32 = if instruction.prefix == SsePrefix::RepNe { 64 } else { 32 };
        let output_width = instruction.operand_bits as u32;
        let input = source_value(context, &load(context, (width / 8) as usize)?, width, 0);
        let (value, flags, _) = integer_conversion(&input, output_width, if opcode == 0x2c { Rounding::Zero } else { mode });
        signal(context.state, flags)?;
        let register = general_register(instruction.register_index)?;
        context
            .registers
            .write(register, output_width as u8, value as u64, false)
            .map_err(|error| SseError::Fault(unsupported(&error.to_string())))?;
        return Ok(());
    }
    let mut output = destination;
    let mut flags = 0u8;
    if opcode == 0x5a {
        let scalar = instruction.prefix == SsePrefix::RepNe || instruction.prefix == SsePrefix::Rep;
        let source_width: u32 = if instruction.prefix == SsePrefix::OperandSize || instruction.prefix == SsePrefix::RepNe {
            64
        } else {
            32
        };
        let target_width: u32 = if source_width == 32 { 64 } else { 32 };
        let count = if scalar { 1 } else { 2 };
        let source = load(context, (count * source_width as usize) / 8)?;
        if !scalar {
            output = [0; 16];
        }
        for index in 0..count {
            let value = source_value(context, &source, source_width, index * source_width as usize / 8);
            let result = finish(context, convert_binary(&value, format_for(target_width), mode));
            if matches!(value, BinaryValue::Finite { denormal: true, .. }) {
                flags |= result.flags | FLAG_DENORMAL_OPERAND;
            } else {
                flags |= result.flags;
            }
            set_lane(&mut output, index, target_width, &encode_binary(&result.value, target_width));
        }
    } else if opcode == 0x5b {
        let source = load(context, 16)?;
        for index in 0..4usize {
            if instruction.prefix == SsePrefix::None {
                let raw = lane(&source, index, 32);
                let value = from_integer(raw.low_u64() as i32 as i128);
                let result = convert_binary(&value, format_for(32), mode);
                flags |= result.flags;
                set_lane(&mut output, index, 32, &encode_binary(&result.value, 32));
            } else if instruction.prefix == SsePrefix::OperandSize || instruction.prefix == SsePrefix::Rep {
                let value = source_value(context, &source, 32, index * 4);
                let (lane_value, lane_flags, _) =
                    integer_conversion(&value, 32, if instruction.prefix == SsePrefix::Rep { Rounding::Zero } else { mode });
                flags |= lane_flags;
                set_lane(&mut output, index, 32, &BigUint::from_u64(lane_value as u64));
            } else {
                return Err(SseError::Fault(unsupported("Reserved 5B conversion prefix")));
            }
        }
    } else if opcode == 0xe6 {
        if instruction.prefix == SsePrefix::Rep {
            let source = load(context, 8)?;
            for index in 0..2usize {
                let raw = lane(&source, index, 32);
                let value = from_integer(raw.low_u64() as i32 as i128);
                let result = convert_binary(&value, format_for(64), mode);
                flags |= result.flags;
                set_lane(&mut output, index, 64, &encode_binary(&result.value, 64));
            }
        } else if instruction.prefix == SsePrefix::OperandSize || instruction.prefix == SsePrefix::RepNe {
            let source = load(context, 16)?;
            output = [0; 16];
            for index in 0..2usize {
                let value = source_value(context, &source, 64, index * 8);
                let (lane_value, lane_flags, _) =
                    integer_conversion(&value, 32, if instruction.prefix == SsePrefix::OperandSize { Rounding::Zero } else { mode });
                flags |= lane_flags;
                set_lane(&mut output, index, 32, &BigUint::from_u64(lane_value as u64));
            }
        } else {
            return Err(SseError::Fault(unsupported("Reserved E6 conversion prefix")));
        }
    } else {
        return Err(SseError::Fault(unsupported("Unsupported conversion opcode")));
    }
    signal(context.state, flags)?;
    place_xmm(context.state, instruction.register_index, &output)?;
    Ok(())
}

fn lane_u64(bytes: &[u8], index: usize, width: u32) -> u64 {
    let offset = index * (width as usize) / 8;
    let mut value = 0u64;
    for i in 0..(width as usize) / 8 {
        value |= (bytes[offset + i] as u64) << (i * 8);
    }
    value
}

fn lane_i64(bytes: &[u8], index: usize, width: u32) -> i64 {
    let value = lane_u64(bytes, index, width);
    if width == 64 {
        value as i64
    } else {
        ((value << (64 - width)) as i64) >> (64 - width)
    }
}

fn set_lane_u64(bytes: &mut [u8], index: usize, width: u32, value: u64) {
    let offset = index * (width as usize) / 8;
    let masked = if width == 64 { value } else { value & ((1u64 << width) - 1) };
    for i in 0..(width as usize) / 8 {
        bytes[offset + i] = ((masked >> (i * 8)) & 0xff) as u8;
    }
}

/// `packedInteger`: MMX/SSE2 packed-integer ALU (66-prefixed).
fn packed_integer(context: &mut SseContext, opcode: u8) -> Result<(), SseError> {
    let instruction = &context.instruction;
    if instruction.prefix != SsePrefix::OperandSize {
        return Err(SseError::Fault(unsupported("MMX packed integer instruction is unsupported")));
    }
    let a = xmm_register(context.state, instruction.register_index)?;
    let b = load(context, 16)?;
    let mut output = [0u8; 16];
    let add_width: u32 = match opcode {
        0xfc => 8,
        0xfd => 16,
        0xfe => 32,
        _ => 0,
    };
    let subtract_width: u32 = match opcode {
        0xf8 => 8,
        0xf9 => 16,
        0xfa => 32,
        _ => 0,
    };
    if add_width != 0 || subtract_width != 0 {
        let width = add_width.max(subtract_width);
        for index in 0..(128 / width) as usize {
            let result = if add_width != 0 {
                lane_u64(&a, index, width).wrapping_add(lane_u64(&b, index, width))
            } else {
                lane_u64(&a, index, width).wrapping_sub(lane_u64(&b, index, width))
            };
            set_lane_u64(&mut output, index, width, result);
        }
    } else if opcode == 0xd4 || opcode == 0xfb {
        let width = if opcode == 0xd4 { 64 } else { 32 };
        for index in 0..(128 / width) as usize {
            let result = if opcode == 0xd4 {
                lane_u64(&a, index, width).wrapping_add(lane_u64(&b, index, width))
            } else {
                lane_u64(&a, index, width).wrapping_sub(lane_u64(&b, index, width))
            };
            set_lane_u64(&mut output, index, width, result);
        }
    } else if (0x64..=0x66).contains(&opcode) || (0x74..=0x76).contains(&opcode) {
        let width: u32 = match opcode % 16 {
            4 => 8,
            5 => 16,
            _ => 32,
        };
        for index in 0..(128 / width) as usize {
            let left = lane_i64(&a, index, width);
            let right = lane_i64(&b, index, width);
            let result = if opcode < 0x70 { left > right } else { left == right };
            set_lane_u64(&mut output, index, width, if result { u64::MAX } else { 0 });
        }
    } else if (0x60..=0x62).contains(&opcode) || (0x68..=0x6a).contains(&opcode) || opcode == 0x6c || opcode == 0x6d {
        let width: u32 = if opcode == 0x6c || opcode == 0x6d {
            64
        } else {
            match opcode & 7 {
                0 => 8,
                1 => 16,
                _ => 32,
            }
        };
        let high = opcode >= 0x68 && opcode != 0x6c;
        let start = if high { (64 / width) as usize } else { 0 };
        for index in 0..(64 / width) as usize {
            set_lane_u64(&mut output, index * 2, width, lane_u64(&a, start + index, width));
            set_lane_u64(&mut output, index * 2 + 1, width, lane_u64(&b, start + index, width));
        }
    } else if opcode == 0xd5 {
        // PMULLW: low 16 bits of the unsigned product (setLane masks).
        for index in 0..8usize {
            let result = lane_u64(&a, index, 16) * lane_u64(&b, index, 16);
            set_lane_u64(&mut output, index, 16, result);
        }
    } else if opcode == 0xe4 || opcode == 0xe5 {
        // PMULHW / word multiply high: word 1 of the 32-bit product.
        for index in 0..8usize {
            let result = if opcode == 0xe4 {
                ((lane_u64(&a, index, 16) as u128 * lane_u64(&b, index, 16) as u128) >> 16) as u64
            } else {
                ((lane_i64(&a, index, 16) * lane_i64(&b, index, 16)) >> 16) as u64
            };
            set_lane_u64(&mut output, index, 16, result);
        }
    } else if opcode == 0xf4 {
        set_lane_u64(&mut output, 0, 64, lane_u64(&a, 0, 32) * lane_u64(&b, 0, 32));
        set_lane_u64(&mut output, 1, 64, lane_u64(&a, 2, 32) * lane_u64(&b, 2, 32));
    } else if opcode == 0xf5 {
        for index in 0..4usize {
            let result = lane_i64(&a, index * 2, 16) * lane_i64(&b, index * 2, 16)
                + lane_i64(&a, index * 2 + 1, 16) * lane_i64(&b, index * 2 + 1, 16);
            set_lane_u64(&mut output, index, 32, result as u64);
        }
    } else if opcode == 0xf6 {
        for half in 0..2usize {
            let mut sum: i64 = 0;
            for index in half * 8..half * 8 + 8 {
                let delta = lane_i64(&a, index, 8) - lane_i64(&b, index, 8);
                sum += if delta < 0 { -delta } else { delta };
            }
            set_lane_u64(&mut output, half, 64, sum as u64);
        }
    } else if [0xd1, 0xd2, 0xd3, 0xe1, 0xe2, 0xf1, 0xf2, 0xf3].contains(&opcode) {
        let width: u32 = match opcode & 15 {
            1 => 16,
            2 => 32,
            _ => 64,
        };
        let count = lane_u64(&b, 0, 64);
        for index in 0..(128 / width) as usize {
            let value = lane_u64(&a, index, width);
            let signed = lane_i64(&a, index, width);
            let shifted: u64 = if opcode >= 0xf0 {
                if count >= width as u64 { 0 } else { value << count }
            } else if opcode >= 0xe0 {
                if count >= width as u64 {
                    if signed < 0 { u64::MAX } else { 0 }
                } else {
                    (signed >> count) as u64
                }
            } else if count >= width as u64 {
                0
            } else {
                value >> count
            };
            set_lane_u64(&mut output, index, width, shifted);
        }
    } else {
        return Err(SseError::Fault(unsupported(&format!("Unsupported packed integer opcode {opcode:x}"))));
    }
    place_xmm(context.state, instruction.register_index, &output)?;
    Ok(())
}

/// `execute`: opcode dispatch in `executeSse` order.
fn execute(context: &mut SseContext) -> Result<(), SseError> {
    let (opcode, prefix) = (context.instruction.opcode, context.instruction.prefix);
    if [0x14, 0x15, 0x28, 0x29, 0x2e, 0x2f, 0x50, 0x54, 0x55, 0x56, 0x57, 0xc6].contains(&opcode)
        && prefix != SsePrefix::None
        && prefix != SsePrefix::OperandSize
    {
        return Err(SseError::Fault(unsupported("Reserved mandatory prefix for SSE instruction")));
    }
    if opcode == 0xae {
        if matches!(operand(context)?, SseOperand::Register(_)) {
            return Err(SseError::Fault(unsupported("MXCSR instruction requires memory")));
        }
        let Some(modrm) = context.instruction.modrm else {
            return Err(SseError::Fault(unsupported("MXCSR instruction requires memory")));
        };
        let group = (modrm >> 3) & 7;
        if group == 2 {
            let value = u32::from_le_bytes(load(context, 4)?.try_into().unwrap());
            if (value & 0xff000000) != 0 {
                return Err(SseFault::Exception {
                    vector: 13,
                    detail: "Reserved MXCSR bits are set",
                }
                .into());
            }
            context.state.mxcsr = value;
        } else if group == 3 {
            let SseOperand::Memory(address) = operand(context)? else {
                return Err(SseError::Fault(unsupported("MXCSR instruction requires memory")));
            };
            context.memory.write(address, &context.state.mxcsr.to_le_bytes()).map_err(SseError::Memory)?;
        } else {
            return Err(SseError::Fault(unsupported(
                "FXSAVE/FXRSTOR/fence opcode is unsupported by the numeric executor",
            )));
        }
        return Ok(());
    }
    if [0x2a, 0x2c, 0x2d, 0x5a, 0x5b, 0xe6].contains(&opcode) {
        return conversions(context, opcode);
    }
    if let Some(operation) = prepare_raw_sse(opcode, prefix, context.instruction.register_index) {
        let source = operand(context)?;
        let outcome = execute_raw_sse(
            &operation,
            source,
            &mut context.state.xmm,
            &mut [0u8; 16],
            &mut *context.memory,
        )
        .map_err(SseError::Memory)?;
        match outcome {
            SseOutcome::Executed => return Ok(()),
            SseOutcome::Unsupported(detail) => {
                return Err(SseError::Fault(SseFault::Unsupported(detail)));
            }
            SseOutcome::Exception { vector, detail } => {
                return Err(SseError::Fault(SseFault::Exception { vector, detail }));
            }
        }
    }
    if opcode == 0x6f || opcode == 0x7f {
        return Err(SseError::Fault(unsupported("MMX move is unsupported")));
    }
    if opcode == 0x6e || opcode == 0x7e {
        if opcode == 0x7e && prefix == SsePrefix::Rep {
            let mut destination = xmm_register(context.state, context.instruction.register_index)?;
            destination.fill(0);
            destination[..8].copy_from_slice(&load(context, 8)?);
            place_xmm(context.state, context.instruction.register_index, &destination)?;
            return Ok(());
        }
        if prefix != SsePrefix::OperandSize {
            return Err(SseError::Fault(unsupported("MMX MOVD/MOVQ is unsupported")));
        }
        let width: u32 = if context.instruction.operand_bits == 64 { 64 } else { 32 };
        if opcode == 0x6e {
            let mut destination = xmm_register(context.state, context.instruction.register_index)?;
            let value = integer_source(context, width)?;
            destination.fill(0);
            destination[..(width as usize) / 8].copy_from_slice(&(value as u64).to_le_bytes()[..(width as usize) / 8]);
            place_xmm(context.state, context.instruction.register_index, &destination)?;
        } else {
            let target = operand(context)?;
            let source = xmm_register(context.state, context.instruction.register_index)?;
            match target {
                SseOperand::Register(index) => {
                    let register = general_register(index)?;
                    context
                        .registers
                        .write(register, width as u8, lane_u64(&source, 0, width), false)
                        .map_err(|error| SseError::Fault(unsupported(&error.to_string())))?;
                }
                SseOperand::Memory(address) => {
                    context.memory.write(address, &source[..(width as usize) / 8]).map_err(SseError::Memory)?;
                }
            }
        }
        return Ok(());
    }
    if opcode == 0xd6 {
        if prefix != SsePrefix::OperandSize {
            return Err(SseError::Fault(unsupported("MMX move is unsupported")));
        }
        let source = xmm_register(context.state, context.instruction.register_index)?;
        let target = operand(context)?;
        match target {
            SseOperand::Register(index) => {
                let mut destination = xmm_register(context.state, index)?;
                destination[8..].fill(0);
                destination[..8].copy_from_slice(&source[..8]);
                place_xmm(context.state, index, &destination)?;
            }
            SseOperand::Memory(address) => context.memory.write(address, &source[..8]).map_err(SseError::Memory)?,
        }
        return Ok(());
    }
    if [0x12, 0x13, 0x16, 0x17].contains(&opcode) {
        if prefix != SsePrefix::None && prefix != SsePrefix::OperandSize {
            return Err(SseError::Fault(unsupported("SSE3 duplicate move is unsupported")));
        }
        let source = operand(context)?;
        let high = opcode == 0x16 || opcode == 0x17;
        if opcode == 0x13 || opcode == 0x17 {
            match source {
                SseOperand::Memory(address) => {
                    let destination = xmm_register(context.state, context.instruction.register_index)?;
                    let start = if high { 8 } else { 0 };
                    context.memory.write(address, &destination[start..start + 8]).map_err(SseError::Memory)?;
                }
                SseOperand::Register(_) => {
                    return Err(SseError::Fault(unsupported("MOVL/MOVH store requires memory")));
                }
            }
        } else {
            let mut destination = xmm_register(context.state, context.instruction.register_index)?;
            match source {
                SseOperand::Memory(address) => {
                    let bytes = context.memory.copy(address, 8).map_err(SseError::Memory)?;
                    let start = if high { 8 } else { 0 };
                    destination[start..start + 8].copy_from_slice(&bytes);
                    place_xmm(context.state, context.instruction.register_index, &destination)?;
                }
                SseOperand::Register(index) => {
                    if prefix == SsePrefix::OperandSize {
                        return Err(SseError::Fault(unsupported("MOVLPD/MOVHPD load requires memory")));
                    }
                    let source_xmm = xmm_register(context.state, index)?;
                    let (from, at) = if high { (0, 8) } else { (8, 0) };
                    destination[at..at + 8].copy_from_slice(&source_xmm[from..from + 8]);
                    place_xmm(context.state, context.instruction.register_index, &destination)?;
                }
            }
        }
        return Ok(());
    }
    if opcode == 0x14 || opcode == 0x15 || opcode == 0xc6 || opcode == 0x70 {
        let source_vec = load(context, 16)?;
        let mut source_bytes = [0u8; 16];
        source_bytes.copy_from_slice(&source_vec);
        let original = xmm_register(context.state, context.instruction.register_index)?;
        let mut output = original;
        if opcode == 0x70 {
            let Some(immediate) = context.instruction.immediate else {
                return Err(SseError::Fault(unsupported("Shuffle requires immediate")));
            };
            if prefix == SsePrefix::OperandSize {
                for index in 0..4usize {
                    let selected = ((immediate >> (2 * index)) & 3) as usize;
                    set_lane_u64(&mut output, index, 32, lane_u64(&source_bytes, selected, 32));
                }
            } else if prefix == SsePrefix::RepNe || prefix == SsePrefix::Rep {
                output = {
                    let mut placed = [0u8; 16];
                    placed[..source_bytes.len()].copy_from_slice(&source_bytes);
                    placed
                };
                let start = if prefix == SsePrefix::Rep { 4 } else { 0 };
                for index in 0..4usize {
                    let selected = start + (((immediate >> (2 * index)) & 3) as usize);
                    set_lane_u64(&mut output, start + index, 16, lane_u64(&source_bytes, selected, 16));
                }
            } else {
                return Err(SseError::Fault(unsupported("MMX shuffle is unsupported")));
            }
        } else {
            let width: u32 = if prefix == SsePrefix::OperandSize { 64 } else { 32 };
            if opcode == 0xc6 {
                let Some(immediate) = context.instruction.immediate else {
                    return Err(SseError::Fault(unsupported("Shuffle requires immediate")));
                };
                let half = (64 / width) as usize;
                for index in 0..(128 / width) as usize {
                    let from = if index < half { &original } else { &source_bytes };
                    let selected = ((immediate >> (index * if width == 32 { 2 } else { 1 })) & if width == 32 { 3 } else { 1 }) as usize;
                    set_lane_u64(&mut output, index, width, lane_u64(from, selected, width));
                }
            } else {
                let half = (64 / width) as usize;
                let start = if opcode == 0x15 { half } else { 0 };
                for index in 0..half {
                    set_lane_u64(&mut output, index * 2, width, lane_u64(&original, start + index, width));
                    set_lane_u64(&mut output, index * 2 + 1, width, lane_u64(&source_bytes, start + index, width));
                }
            }
        }
        place_xmm(context.state, context.instruction.register_index, &output)?;
        return Ok(());
    }
    if opcode == 0x50 || opcode == 0xd7 {
        let SseOperand::Register(index) = operand(context)? else {
            return Err(SseError::Fault(unsupported("MOVMSK/PMOVMSKB requires a register source")));
        };
        let source = xmm_register(context.state, index)?;
        let width: u32 = if opcode == 0xd7 {
            8
        } else if prefix == SsePrefix::OperandSize {
            64
        } else {
            32
        };
        if opcode == 0xd7 && prefix != SsePrefix::OperandSize {
            return Err(SseError::Fault(unsupported("MMX PMOVMSKB is unsupported")));
        }
        let mut mask = 0u64;
        for lane_index in 0..(128 / width) as usize {
            if (lane_u64(&source, lane_index, width) >> (width - 1)) & 1 != 0 {
                mask |= 1u64 << lane_index;
            }
        }
        let register = general_register(context.instruction.register_index)?;
        context
            .registers
            .write(register, 32, mask, false)
            .map_err(|error| SseError::Fault(unsupported(&error.to_string())))?;
        return Ok(());
    }
    if opcode == 0x2e || opcode == 0x2f {
        let width: u32 = if prefix == SsePrefix::OperandSize { 64 } else { 32 };
        let destination = xmm_register(context.state, context.instruction.register_index)?;
        let left = source_value(context, &destination, width, 0);
        let right = source_value(context, &load(context, (width / 8) as usize)?, width, 0);
        let comparison = compare_binary(&left, &right);
        let nan = (matches!(&left, BinaryValue::Nan { .. }) && (opcode == 0x2f || matches!(&left, BinaryValue::Nan { signaling: true, .. })))
            || (matches!(&right, BinaryValue::Nan { .. }) && (opcode == 0x2f || matches!(&right, BinaryValue::Nan { signaling: true, .. })));
        let denormal = matches!(&left, BinaryValue::Finite { denormal: true, .. })
            || matches!(&right, BinaryValue::Finite { denormal: true, .. });
        signal(context.state, if nan { FLAG_INVALID } else if denormal { FLAG_DENORMAL_OPERAND } else { 0 })?;
        context.state.flags.carry = comparison == BinaryOrdering::Less || comparison == BinaryOrdering::Unordered;
        context.state.flags.zero = comparison == BinaryOrdering::Equal || comparison == BinaryOrdering::Unordered;
        context.state.flags.parity = comparison == BinaryOrdering::Unordered;
        return Ok(());
    }
    if [0x51, 0x58, 0x59, 0x5c, 0x5d, 0x5e, 0x5f, 0xc2].contains(&opcode) {
        return floating(context, opcode);
    }
    if opcode == 0xc4 || opcode == 0xc5 {
        let Some(immediate) = context.instruction.immediate else {
            return Err(SseError::Fault(unsupported("PINSRW/PEXTRW requires SSE2 prefix and immediate")));
        };
        if prefix != SsePrefix::OperandSize {
            return Err(SseError::Fault(unsupported("PINSRW/PEXTRW requires SSE2 prefix and immediate")));
        }
        let index = (immediate & 7) as usize;
        if opcode == 0xc4 {
            let mut destination = xmm_register(context.state, context.instruction.register_index)?;
            let source = operand(context)?;
            let value = match source {
                SseOperand::Register(source_index) => {
                    let register = general_register(source_index)?;
                    context.registers.read(register, 32, false).map_err(|error| SseError::Fault(unsupported(&error.to_string())))?
                        as u64
                }
                SseOperand::Memory(address) => {
                    let bytes = context.memory.copy(address, 2).map_err(SseError::Memory)?;
                    read_bits(&bytes).low_u64()
                }
            };
            set_lane_u64(&mut destination, index, 16, value);
            place_xmm(context.state, context.instruction.register_index, &destination)?;
        } else {
            let SseOperand::Register(source_index) = operand(context)? else {
                return Err(SseError::Fault(unsupported("PEXTRW requires XMM source")));
            };
            let source = xmm_register(context.state, source_index)?;
            let register = general_register(context.instruction.register_index)?;
            context
                .registers
                .write(register, 32, lane_u64(&source, index, 16), false)
                .map_err(|error| SseError::Fault(unsupported(&error.to_string())))?;
        }
        return Ok(());
    }
    if [0x71, 0x72, 0x73].contains(&opcode) {
        let (target, immediate, modrm) = (
            operand(context)?,
            context.instruction.immediate,
            context.instruction.modrm,
        );
        if prefix != SsePrefix::OperandSize || immediate.is_none() || modrm.is_none() || !matches!(target, SseOperand::Register(_)) {
            return Err(SseError::Fault(unsupported("Immediate packed shift requires SSE2 register and immediate")));
        }
        let immediate = immediate.unwrap();
        let modrm = modrm.unwrap();
        let group = (modrm >> 3) & 7;
        let SseOperand::Register(index) = target else {
            unreachable!()
        };
        let count = immediate as u64;
        let mut register = xmm_register(context.state, index)?;
        let original = register;
        if opcode == 0x73 && (group == 3 || group == 7) {
            let raw = read_bits(&original);
            let shifted = if count >= 16 {
                BigUint::zero()
            } else if group == 3 {
                raw.shr((count * 8) as usize)
            } else {
                raw.shl((count * 8) as usize)
            };
            let encoded = write_bits(&shifted, 16);
            register.copy_from_slice(&encoded);
            place_xmm(context.state, index, &register)?;
            return Ok(());
        }
        if group != 2 && group != 4 && group != 6 {
            return Err(SseError::Fault(unsupported("Reserved packed shift group")));
        }
        let width: u32 = match opcode {
            0x71 => 16,
            0x72 => 32,
            _ => 64,
        };
        if width == 64 && group == 4 {
            return Err(SseError::Fault(unsupported("PSRAQ is unavailable in legacy SSE2")));
        }
        for lane_index in 0..(128 / width) as usize {
            let value = lane_u64(&original, lane_index, width);
            let signed = lane_i64(&original, lane_index, width);
            let shifted: u64 = if group == 4 {
                if count >= width as u64 {
                    if signed < 0 { u64::MAX } else { 0 }
                } else {
                    (signed >> count) as u64
                }
            } else if count >= width as u64 {
                0
            } else if group == 2 {
                value >> count
            } else {
                value << count
            };
            set_lane_u64(&mut register, lane_index, width, shifted);
        }
        place_xmm(context.state, index, &register)?;
        return Ok(());
    }
    packed_integer(context, opcode)
}

/// `executeSse`.
pub fn execute_sse(context: &mut SseContext) -> Result<SseOutcome, X87Error> {
    match execute(context) {
        Ok(()) => Ok(SseOutcome::Executed),
        Err(SseError::Fault(SseFault::Unsupported(detail))) => Ok(SseOutcome::Unsupported(detail)),
        Err(SseError::Fault(SseFault::Exception { vector, detail })) => {
            Ok(SseOutcome::Exception { vector, detail })
        }
        Err(SseError::Memory(error)) => Err(error),
    }
}

#[cfg(test)]
mod tests_sse {
    use super::*;
    use crate::guest_regs::Architecture;

    struct FlatMemory {
        data: Vec<u8>,
    }

    impl X87Memory for FlatMemory {
        fn copy(&self, address: u64, byte_length: usize) -> Result<Vec<u8>, X87Error> {
            let start = address as usize;
            if start.checked_add(byte_length).is_none_or(|end| end > self.data.len()) {
                return Err(X87Error::MemoryFault(crate::x87::MemoryFaultInfo::unmapped(
                    crate::x87::Access::Read,
                    address,
                    byte_length as u64,
                )));
            }
            Ok(self.data[start..start + byte_length].to_vec())
        }

        fn copy_into(&self, address: u64, destination: &mut [u8]) -> Result<(), X87Error> {
            let start = address as usize;
            if start.checked_add(destination.len()).is_none_or(|end| end > self.data.len()) {
                return Err(X87Error::MemoryFault(crate::x87::MemoryFaultInfo::unmapped(
                    crate::x87::Access::Read,
                    address,
                    destination.len() as u64,
                )));
            }
            destination.copy_from_slice(&self.data[start..start + destination.len()]);
            Ok(())
        }

        fn write(&mut self, address: u64, bytes: &[u8]) -> Result<(), X87Error> {
            let start = address as usize;
            if start.checked_add(bytes.len()).is_none_or(|end| end > self.data.len()) {
                return Err(X87Error::MemoryFault(crate::x87::MemoryFaultInfo::unmapped(
                    crate::x87::Access::Write,
                    address,
                    bytes.len() as u64,
                )));
            }
            self.data[start..start + bytes.len()].copy_from_slice(bytes);
            Ok(())
        }

        fn is_managed(&self) -> bool {
            false
        }
    }

    fn fresh_state() -> SseState {
        SseState::default()
    }

    fn registers() -> IntegerRegisterFile {
        IntegerRegisterFile::new(Architecture::X86_64)
    }

    #[test]
    fn packed_single_add() {
        let mut state = fresh_state();
        (1.5f32).to_le_bytes().iter().enumerate().for_each(|(i, byte)| state.xmm[i] = *byte);
        let mut memory = FlatMemory { data: vec![0u8; 64] };
        let mut value = 2.5f32.to_le_bytes().to_vec();
        value.extend_from_slice(&2.5f32.to_le_bytes());
        value.extend_from_slice(&2.5f32.to_le_bytes());
        value.extend_from_slice(&2.5f32.to_le_bytes());
        memory.write(0, &value).unwrap();
        let mut regs = registers();
        let outcome = execute_sse(&mut SseContext {
            instruction: SseInstruction {
                opcode: 0x58,
                prefix: SsePrefix::None,
                register_index: 0,
                operand: Some(SseOperand::Memory(0)),
                operand_bits: 32,
                immediate: None,
                modrm: None,
            },
            state: &mut state,
            registers: &mut regs,
            memory: &mut memory,
        })
        .unwrap();
        assert_eq!(outcome, SseOutcome::Executed);
        let lane0 = f32::from_le_bytes([state.xmm[0], state.xmm[1], state.xmm[2], state.xmm[3]]);
        assert_eq!(lane0, 4.0);
    }

    #[test]
    fn packed_byte_add_and_mask() {
        let mut state = fresh_state();
        state.xmm[..16].copy_from_slice(&[200u8; 16]);
        let mut memory = FlatMemory { data: vec![100u8; 16] };
        let mut regs = registers();
        let outcome = execute_sse(&mut SseContext {
            instruction: SseInstruction {
                opcode: 0xfc,
                prefix: SsePrefix::OperandSize,
                register_index: 0,
                operand: Some(SseOperand::Memory(0)),
                operand_bits: 32,
                immediate: None,
                modrm: None,
            },
            state: &mut state,
            registers: &mut regs,
            memory: &mut memory,
        })
        .unwrap();
        assert_eq!(outcome, SseOutcome::Executed);
        assert!(state.xmm[..16].iter().all(|byte| *byte == 44)); // 200 + 100 wraps.
        // MOVMSKPS collects the four sign bits of the first lanes
        // (MSB of each 32-bit lane = high byte of its little-endian word).
        let mut state = fresh_state();
        state.xmm[3] = 0x80;
        state.xmm[7] = 0x80;
        let mut regs = registers();
        let mut memory = FlatMemory { data: vec![] };
        let outcome = execute_sse(&mut SseContext {
            instruction: SseInstruction {
                opcode: 0x50,
                prefix: SsePrefix::None,
                register_index: 1,
                operand: Some(SseOperand::Register(0)),
                operand_bits: 32,
                immediate: None,
                modrm: None,
            },
            state: &mut state,
            registers: &mut regs,
            memory: &mut memory,
        })
        .unwrap();
        assert_eq!(outcome, SseOutcome::Executed);
        assert_eq!(regs.read(Register::Rcx, 32, false).unwrap(), 3);
    }

    #[test]
    fn compare_and_shuffle() {
        let mut state = fresh_state();
        state.xmm[..4].copy_from_slice(&1.0f32.to_le_bytes());
        state.xmm[4..8].copy_from_slice(&2.0f32.to_le_bytes());
        let mut memory = FlatMemory { data: vec![0u8; 64] };
        let mut regs = registers();
        let outcome = execute_sse(&mut SseContext {
            instruction: SseInstruction {
                opcode: 0x2f,
                prefix: SsePrefix::None,
                register_index: 0,
                operand: Some(SseOperand::Register(1)),
                operand_bits: 32,
                immediate: None,
                modrm: None,
            },
            state: &mut state,
            registers: &mut regs,
            memory: &mut memory,
        })
        .unwrap();
        assert_eq!(outcome, SseOutcome::Executed);
        // 1.0 < 0.0 memory is false: both operands here are 1.0/2.0 vs 0.0.
        let mut state = fresh_state();
        state.xmm[..4].copy_from_slice(&3.0f32.to_le_bytes());
        let mut memory = FlatMemory { data: vec![] };
        let mut regs = registers();
        // Self-comparison is equal: ZF set, CF clear.
        let outcome = execute_sse(&mut SseContext {
            instruction: SseInstruction {
                opcode: 0x2f,
                prefix: SsePrefix::None,
                register_index: 0,
                operand: Some(SseOperand::Register(0)),
                operand_bits: 32,
                immediate: None,
                modrm: None,
            },
            state: &mut state,
            registers: &mut regs,
            memory: &mut memory,
        })
        .unwrap();
        assert_eq!(outcome, SseOutcome::Executed);
        assert!(!state.flags.carry && state.flags.zero);
        // Zero vs zero clears everything.
        let mut state = fresh_state();
        let mut memory = FlatMemory { data: vec![] };
        let mut regs = registers();
        let outcome = execute_sse(&mut SseContext {
            instruction: SseInstruction {
                opcode: 0x2f,
                prefix: SsePrefix::None,
                register_index: 0,
                operand: Some(SseOperand::Register(0)),
                operand_bits: 32,
                immediate: None,
                modrm: None,
            },
            state: &mut state,
            registers: &mut regs,
            memory: &mut memory,
        })
        .unwrap();
        assert_eq!(outcome, SseOutcome::Executed);
        assert!(!state.flags.carry && state.flags.zero);
        // PSHUFD reversal.
        let mut state = fresh_state();
        for index in 0..4usize {
            state.xmm[index * 4..index * 4 + 4].copy_from_slice(&(index as f32).to_le_bytes());
        }
        let mut memory = FlatMemory { data: vec![] };
        let mut regs = registers();
        let outcome = execute_sse(&mut SseContext {
            instruction: SseInstruction {
                opcode: 0x70,
                prefix: SsePrefix::OperandSize,
                register_index: 0,
                operand: Some(SseOperand::Register(0)),
                operand_bits: 32,
                immediate: Some(0x1b),
                modrm: None,
            },
            state: &mut state,
            registers: &mut regs,
            memory: &mut memory,
        })
        .unwrap();
        assert_eq!(outcome, SseOutcome::Executed);
        let lane0 = f32::from_le_bytes([state.xmm[0], state.xmm[1], state.xmm[2], state.xmm[3]]);
        assert_eq!(lane0, 3.0);
    }

    #[test]
    fn movd_pinsrw_pextrw_and_shift() {
        let mut state = fresh_state();
        let mut memory = FlatMemory { data: vec![] };
        let mut regs = registers();
        regs.write(Register::Rax, 32, 0x1234_5678, false).unwrap();
        // MOVD xmm0, eax.
        let outcome = execute_sse(&mut SseContext {
            instruction: SseInstruction {
                opcode: 0x6e,
                prefix: SsePrefix::OperandSize,
                register_index: 0,
                operand: Some(SseOperand::Register(0)),
                operand_bits: 32,
                immediate: None,
                modrm: None,
            },
            state: &mut state,
            registers: &mut regs,
            memory: &mut memory,
        })
        .unwrap();
        assert_eq!(outcome, SseOutcome::Executed);
        assert_eq!(lane_u64(&state.xmm[..16], 0, 32), 0x1234_5678);
        assert!(state.xmm[4..].iter().all(|byte| *byte == 0));
        // PINSRW xmm0, eax, 2.
        let outcome = execute_sse(&mut SseContext {
            instruction: SseInstruction {
                opcode: 0xc4,
                prefix: SsePrefix::OperandSize,
                register_index: 0,
                operand: Some(SseOperand::Register(0)),
                operand_bits: 32,
                immediate: Some(2),
                modrm: None,
            },
            state: &mut state,
            registers: &mut regs,
            memory: &mut memory,
        })
        .unwrap();
        assert_eq!(outcome, SseOutcome::Executed);
        assert_eq!(lane_u64(&state.xmm[..16], 2, 16), 0x5678);
        // PEXTRW ecx, xmm0, 2.
        let outcome = execute_sse(&mut SseContext {
            instruction: SseInstruction {
                opcode: 0xc5,
                prefix: SsePrefix::OperandSize,
                register_index: 1,
                operand: Some(SseOperand::Register(0)),
                operand_bits: 32,
                immediate: Some(2),
                modrm: None,
            },
            state: &mut state,
            registers: &mut regs,
            memory: &mut memory,
        })
        .unwrap();
        assert_eq!(outcome, SseOutcome::Executed);
        assert_eq!(regs.read(Register::Rcx, 32, false).unwrap(), 0x5678);
        // PSLLW xmm0, 1 (group 6).
        let outcome = execute_sse(&mut SseContext {
            instruction: SseInstruction {
                opcode: 0x71,
                prefix: SsePrefix::OperandSize,
                register_index: 0,
                operand: Some(SseOperand::Register(0)),
                operand_bits: 32,
                immediate: Some(1),
                modrm: Some(0b00110000),
            },
            state: &mut state,
            registers: &mut regs,
            memory: &mut memory,
        })
        .unwrap();
        assert_eq!(outcome, SseOutcome::Executed);
        assert_eq!(lane_u64(&state.xmm[..16], 0, 16), 0xacf0); // 0x5678 << 1.
    }

    #[test]
    fn mxcsr_and_unsupported() {
        let mut state = fresh_state();
        let mut memory = FlatMemory { data: vec![0u8; 16] };
        memory.write(0, &0x0080u32.to_le_bytes()).unwrap();
        let mut regs = registers();
        let outcome = execute_sse(&mut SseContext {
            instruction: SseInstruction {
                opcode: 0xae,
                prefix: SsePrefix::None,
                register_index: 0,
                operand: Some(SseOperand::Memory(0)),
                operand_bits: 32,
                immediate: None,
                modrm: Some(0b00010000),
            },
            state: &mut state,
            registers: &mut regs,
            memory: &mut memory,
        })
        .unwrap();
        assert_eq!(outcome, SseOutcome::Executed);
        assert_eq!(state.mxcsr, 0x80);
        // Reserved bits are an exception.
        memory.write(0, &0xff00_0000u32.to_le_bytes()).unwrap();
        let outcome = execute_sse(&mut SseContext {
            instruction: SseInstruction {
                opcode: 0xae,
                prefix: SsePrefix::None,
                register_index: 0,
                operand: Some(SseOperand::Memory(0)),
                operand_bits: 32,
                immediate: None,
                modrm: Some(0b00010000),
            },
            state: &mut state,
            registers: &mut regs,
            memory: &mut memory,
        })
        .unwrap();
        assert_eq!(outcome, SseOutcome::Exception { vector: 13, detail: "Reserved MXCSR bits are set" });
        // Unknown opcode and reserved prefix are unsupported.
        let mut state = fresh_state();
        let outcome = execute_sse(&mut SseContext {
            instruction: SseInstruction {
                opcode: 0x00,
                prefix: SsePrefix::None,
                register_index: 0,
                operand: None,
                operand_bits: 32,
                immediate: None,
                modrm: None,
            },
            state: &mut state,
            registers: &mut regs,
            memory: &mut memory,
        })
        .unwrap();
        assert!(matches!(outcome, SseOutcome::Unsupported(_)));
        let outcome = execute_sse(&mut SseContext {
            instruction: SseInstruction {
                opcode: 0x28,
                prefix: SsePrefix::RepNe,
                register_index: 0,
                operand: Some(SseOperand::Register(0)),
                operand_bits: 32,
                immediate: None,
                modrm: None,
            },
            state: &mut state,
            registers: &mut regs,
            memory: &mut memory,
        })
        .unwrap();
        assert_eq!(
            outcome,
            SseOutcome::Unsupported("Reserved mandatory prefix for SSE instruction".to_string())
        );
    }
}