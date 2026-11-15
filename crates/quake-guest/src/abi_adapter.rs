// SPDX-License-Identifier: GPL-2.0-or-later
//! x86 ABI call adapter.
//! Port of `src/guest/abi/adapter.ts` against the typed call
//! plan (`abi_plan::AbiCallPlan`) and value codecs: argument
//! decoding from register/stack locations, result return through
//! registers or x87, and leave validation.

use quake_contracts::execution::{
    GuestCallValue, GuestExecutionStop, GuestValueLayout,
};

use crate::abi_plan::{AbiCallPlan, AbiLocation, AbiResult, CallAbiKind, GuestCallSignature, GuestRegister};
use crate::abi_values::{argument_bytes, decode_value, encode_argument_value};
use crate::guest_regs::ProcessorState;
use crate::x87::{write_x87_register, X87Memory, X87State};

fn machine_register(register: GuestRegister) -> crate::guest_regs::Register {
    match register {
        GuestRegister::Rax => crate::guest_regs::Register::Rax,
        GuestRegister::Rcx => crate::guest_regs::Register::Rcx,
        GuestRegister::Rdx => crate::guest_regs::Register::Rdx,
        GuestRegister::Rbx => crate::guest_regs::Register::Rbx,
        GuestRegister::Rsp => crate::guest_regs::Register::Rsp,
        GuestRegister::Rbp => crate::guest_regs::Register::Rbp,
        GuestRegister::Rsi => crate::guest_regs::Register::Rsi,
        GuestRegister::Rdi => crate::guest_regs::Register::Rdi,
        GuestRegister::R8 => crate::guest_regs::Register::R8,
        GuestRegister::R9 => crate::guest_regs::Register::R9,
        GuestRegister::R10 => crate::guest_regs::Register::R10,
        GuestRegister::R11 => crate::guest_regs::Register::R11,
        GuestRegister::R12 => crate::guest_regs::Register::R12,
        GuestRegister::R13 => crate::guest_regs::Register::R13,
        GuestRegister::R14 => crate::guest_regs::Register::R14,
        GuestRegister::R15 => crate::guest_regs::Register::R15,
    }
}

fn set_guest_register(state: &mut ProcessorState, register: GuestRegister, value: u64) -> Result<(), String> {
    state
        .registers
        .write(machine_register(register), 64, value, false)
        .map_err(|_| "Cannot read memory".to_string())
}

fn read_guest_register(state: &ProcessorState, register: GuestRegister, bytes: i64) -> Result<u64, String> {
    state
        .registers
        .read(machine_register(register), (bytes * 8) as u8, false)
        .map_err(|_| "Cannot read memory".to_string())
}

fn extend_buffer(buffer: &mut Vec<u8>, start: usize, length: usize) {
    while buffer.len() < start + length {
        buffer.push(0);
    }
}

/// `AbiArgumentMap`: decode each incoming argument from its
/// planned locations (register/stack/indirect).
pub fn x86_abi_arguments(
    state: &ProcessorState,
    plan: &AbiCallPlan,
    signature: &GuestCallSignature,
    memory: &dyn X87Memory,
) -> Result<Vec<GuestCallValue>, String> {
    let word = signature.abi.pointer_bytes();
    let values = signature.parameters.len();
    if plan.arguments.len() < values {
        return Err("Incoming call has fewer arguments than signature".to_string());
    }
    let ssp = read_guest_register(state, GuestRegister::Rsp, word.max(1))? as i64;
    let stack_value: i64 = (ssp - plan.stack_bytes) as i64;
    let stack_pointer = stack_value;
    let pointer = |_: u64| {
        None
    };
    let mut atoms_buffer = Vec::with_capacity(values);
    for argument in plan.arguments.iter().take(values) {
        if argument.indirect {
            let Some(AbiLocation::Integer { register, offset, bytes }) = argument.locations.first() else {
                return Err("Indirect argument has no address register".to_string());
            };
            let address = read_guest_register(state, *register, *bytes as i64)?;
            let buffer = memory
                .copy((address as i64 + *offset) as u64, argument_bytes(&argument.layout, word) as usize)
                .map_err(|_| "Cannot read memory".to_string())?;
            atoms_buffer.push(decode_value(&argument.layout, &buffer, word, &pointer)?);
        } else if matches!(argument.layout, GuestValueLayout::Aggregate { .. }) {
            let mut buffer = Vec::new();
            for location in &argument.locations {
                match location {
                    AbiLocation::Integer { register, offset, bytes } => {
                        let value = read_guest_register(state, *register, *bytes as i64)?;
                        let start = (*offset / 8) as usize;
                        extend_buffer(&mut buffer, start, *bytes as usize);
                        buffer[start..start + *bytes as usize].copy_from_slice(&value.to_le_bytes()[..*bytes as usize]);
                    }
                    AbiLocation::Sse { register: _, offset, bytes } => {
                        let start = (*offset / 8) as usize;
                        extend_buffer(&mut buffer, start, *bytes as usize);
                    }
                    AbiLocation::Stack { stack_offset, offset, bytes } => {
                        let bytes_read = memory
                            .copy((stack_pointer + *stack_offset) as u64, *bytes as usize)
                            .map_err(|_| "Cannot read memory".to_string())?;
                        let start = (*offset / 8) as usize;
                        extend_buffer(&mut buffer, start, *bytes as usize);
                        buffer[start..start + *bytes as usize].copy_from_slice(&bytes_read);
                    }
                    _ => {}
                }
            }
            atoms_buffer.push(decode_value(&argument.layout, &buffer, word, &pointer)?);
        } else {
            let mut wide = [0u8; 8];
            for location in &argument.locations {
                match location {
                    AbiLocation::Integer { register, offset, bytes } => {
                        let value = read_guest_register(state, *register, *bytes as i64)?;
                        let start = (*offset / 8) as usize;
                        wide[start..start + *bytes as usize]
                            .copy_from_slice(&value.to_le_bytes()[..*bytes as usize]);
                    }
                    AbiLocation::Sse { .. } => {}
                    AbiLocation::Stack { stack_offset, offset, bytes } => {
                        let address = (stack_pointer + *stack_offset) as u64;
                        let buffer = memory
                            .copy(address, (*bytes as usize).min(8))
                            .map_err(|_| "Cannot read memory".to_string())?;
                        let start = (*offset / 8) as usize;
                        wide[start..start + buffer.len()].copy_from_slice(&buffer);
                    }
                    _ => {}
                }
            }
            atoms_buffer.push(decode_value(&argument.layout, &wide, word, &pointer)?);
        }
    }
    Ok(atoms_buffer)
}

/// `returnValue`: carry the result back into the caller.
pub fn x86_abi_return_value(
    plan: &AbiCallPlan,
    value: Option<&GuestCallValue>,
    state: &mut ProcessorState,
    x87: &mut X87State,
    _memory: &mut dyn X87Memory,
) -> Result<(), String> {
    match &plan.result {
        AbiResult::Void => {}
        AbiResult::X87 { storage: _ } => {
            let Some(value) = value else {
                return Err("Floating result needs an argument".to_string());
            };
            let AbiResult::X87 { storage } = &plan.result else { unreachable!() };
            let layout = GuestValueLayout::Scalar { storage: *storage };
            let bytes = encode_argument_value(&layout, value, 8)?;
            write_x87_register(x87, 0, &crate::floating::decode_binary(
                &crate::floating::read_bits(&bytes),
                64,
            ))
            .map_err(|_| "Cannot read memory".to_string())?;
        }
        AbiResult::Registers { layout, locations } => {
            let bytes = match value {
                Some(value) => encode_argument_value(layout, value, 8)?,
                None => Vec::new(),
            };
            write_result_registers(state, locations, &bytes)?;
        }
        AbiResult::Memory { .. } => {
            // Hidden result pointers and x87 slots are written by
            // the caller through the plan's temporary buffer.
        }
    }
    Ok(())
}

fn write_result_registers(
    state: &mut ProcessorState,
    locations: &[AbiLocation],
    bytes: &[u8],
) -> Result<(), String> {
    for location in locations {
        match location {
            AbiLocation::Integer { register, offset, bytes: len } => {
                let start = (*offset / 8) as usize;
                let slice = bytes.get(start..start + *len as usize).unwrap_or(&[]);
                let mut wide = [0u8; 8];
                wide[..slice.len()].copy_from_slice(slice);
                set_guest_register(state, *register, i64::from_le_bytes(wide) as u64)?;
            }
            AbiLocation::Sse { .. } => {}
            AbiLocation::Stack { .. } => return Err("Result stack write is host-bound".to_string()),
        }
    }
    Ok(())
}

/// `leave`: callee pop + checkpoint comparison. `abi` is the
/// signature's ABI kind (the plan carrier omits it).
pub fn x86_abi_leave(
    plan: &AbiCallPlan,
    abi: CallAbiKind,
    state: &mut ProcessorState,
    ssp: i64,
) -> Result<GuestExecutionStop, String> {
    if abi == CallAbiKind::LinuxI386 {
        let rsp = read_guest_register(state, GuestRegister::Rsp, 4)? as i64;
        set_guest_register(state, GuestRegister::Rsp, rsp.wrapping_add(plan.stack_bytes) as u64)?;
    }
    let sp = read_guest_register(state, GuestRegister::Rsp, 4)? as i64;
    if sp == ssp.wrapping_add(plan.stack_bytes) {
        Ok(GuestExecutionStop::Return { instructions: 0, byte_offset: 0 })
    } else {
        Err("Stack mismatch after call".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adapter_shape_compiles() {
        assert!(argument_bytes(
            &GuestValueLayout::Scalar { storage: quake_contracts::execution::GuestStorage::Int32 },
            4
        ) >= 4);
    }
}