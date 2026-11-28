// SPDX-License-Identifier: GPL-2.0-or-later
//! x64 operand read/write dispatch.
//! Port of `effectiveOperandOffset` (wraps `x64_decode::effective_offset`),
//! `operandAddress`, `readOperand`, `writeOperand`, and `writableOperand`
//! in `src/guest/x64/decoder.ts`.

use crate::guest_regs::{ProcessorState, Register};
use crate::x64_decode::{
    canonical_address, effective_offset, Segment, X64Error, X64MemoryOperand, X64Operand,
};
use crate::x87::X87Memory;

/// Memory access kind for `operandAddress`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestAccess {
    Read,
    Write,
}

fn register_of(index: u8) -> Option<Register> {
    match index {
        0 => Some(Register::Rax),
        1 => Some(Register::Rcx),
        2 => Some(Register::Rdx),
        3 => Some(Register::Rbx),
        4 => Some(Register::Rsp),
        5 => Some(Register::Rbp),
        6 => Some(Register::Rsi),
        7 => Some(Register::Rdi),
        8 => Some(Register::R8),
        9 => Some(Register::R9),
        10 => Some(Register::R10),
        11 => Some(Register::R11),
        12 => Some(Register::R12),
        13 => Some(Register::R13),
        14 => Some(Register::R14),
        15 => Some(Register::R15),
        _ => None,
    }
}

fn read_register(state: &ProcessorState, index: u8, width: u32) -> Result<u64, X64Error> {
    let Some(register) = register_of(index) else {
        return Err(X64Error::ProcessorFault {
            vector: 6,
            detail: "Invalid register index",
        });
    };
    if !(8..=64).contains(&width) {
        return Err(X64Error::Unsupported("Invalid operand width"));
    }
    state
        .registers
        .read(register, width as u8, false)
        .map_err(|_| X64Error::ProcessorFault {
            vector: 6,
            detail: "Invalid register index",
        })
}

/// `effectiveOperandOffset`.
pub fn effective_operand_offset(
    state: &ProcessorState,
    operand: &X64MemoryOperand,
    next_ip: u64,
) -> Result<u64, X64Error> {
    for index in [operand.base, operand.index].into_iter().flatten() {
        register_of(index).ok_or(X64Error::ProcessorFault {
            vector: 6,
            detail: "Invalid register index",
        })?;
    }
    Ok(effective_offset(operand, next_ip, &|index, width| {
        read_register(state, index, width).unwrap_or(0)
    }))
}

/// `operandAddress`: segment base + effective offset, canonical and
/// null checked (`guestAddress`).
pub fn operand_address(
    state: &ProcessorState,
    operand: &X64MemoryOperand,
    next_ip: u64,
) -> Result<u64, X64Error> {
    let segment_base = match operand.segment {
        None => 0,
        Some(Segment::Fs) => state.segments.fs.base,
        Some(Segment::Gs) => state.segments.gs.base,
    };
    let address = effective_operand_offset(state, operand, next_ip)?.wrapping_add(segment_base);
    let canonical = canonical_address(address)?;
    if canonical == 0 {
        return Err(X64Error::ProcessorFault {
            vector: 13,
            detail: "null guest address",
        });
    }
    Ok(canonical)
}

fn read_memory(memory: &dyn X87Memory, address: u64, width: u32) -> Result<u64, X64Error> {
    let bytes = memory
        .copy(address, (width / 8) as usize)
        .map_err(|_| X64Error::OutOfBounds)?;
    let mut buffer = [0u8; 8];
    buffer[..bytes.len()].copy_from_slice(&bytes);
    Ok(u64::from_le_bytes(buffer))
}

fn write_memory(
    memory: &mut dyn X87Memory,
    address: u64,
    width: u32,
    value: u64,
) -> Result<(), X64Error> {
    let masked = if width >= 64 {
        value
    } else {
        value & ((1u64 << width) - 1)
    };
    memory
        .write(address, &masked.to_le_bytes()[..(width / 8) as usize])
        .map_err(|_| X64Error::OutOfBounds)
}

/// `readOperand`.
pub fn read_operand(
    state: &ProcessorState,
    memory: &dyn X87Memory,
    operand: &X64Operand,
    next_ip: u64,
) -> Result<u64, X64Error> {
    match operand {
        X64Operand::Register(register) => {
            let actual = if register.high_byte && register.index >= 4 {
                register.index - 4
            } else {
                register.index
            };
            let Some(register_enum) = register_of(actual) else {
                return Err(X64Error::ProcessorFault {
                    vector: 6,
                    detail: "Invalid register index",
                });
            };
            if !(8..=64).contains(&register.width) {
                return Err(X64Error::Unsupported("Invalid operand width"));
            }
            state
                .registers
                .read(register_enum, register.width as u8, register.high_byte)
                .map_err(|_| X64Error::ProcessorFault {
                    vector: 6,
                    detail: "Invalid register index",
                })
        }
        X64Operand::Memory(memory_operand) => {
            let address = operand_address(state, memory_operand, next_ip)?;
            read_memory(memory, address, memory_operand.width)
        }
    }
}

/// `writeOperand` (value normalized to width).
pub fn write_operand(
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    operand: &X64Operand,
    next_ip: u64,
    value: u64,
) -> Result<(), X64Error> {
    match operand {
        X64Operand::Register(register) => {
            let actual = if register.high_byte && register.index >= 4 {
                register.index - 4
            } else {
                register.index
            };
            let Some(register_enum) = register_of(actual) else {
                return Err(X64Error::ProcessorFault {
                    vector: 6,
                    detail: "Invalid register index",
                });
            };
            if !(8..=64).contains(&register.width) {
                return Err(X64Error::Unsupported("Invalid operand width"));
            }
            state
                .registers
                .write(
                    register_enum,
                    register.width as u8,
                    value,
                    register.high_byte,
                )
                .map_err(|_| X64Error::ProcessorFault {
                    vector: 6,
                    detail: "Invalid register index",
                })
        }
        X64Operand::Memory(memory_operand) => {
            let address = operand_address(state, memory_operand, next_ip)?;
            write_memory(memory, address, memory_operand.width, value)
        }
    }
}

/// `writableOperand`: write-checked range probe for memory operands.
pub fn writable_operand(
    state: &ProcessorState,
    memory: &dyn X87Memory,
    operand: &X64Operand,
    next_ip: u64,
) -> Result<(), X64Error> {
    let X64Operand::Memory(memory_operand) = operand else {
        return Ok(());
    };
    let address = operand_address(state, memory_operand, next_ip)?;
    // `memory.check` publishes a fault for unreadable ranges; the flat
    // copy probe is byte-identical for permission-agnostic memory.
    memory
        .copy(address, (memory_operand.width / 8) as usize)
        .map_err(|_| X64Error::OutOfBounds)?;
    Ok(())
}
