// SPDX-License-Identifier: GPL-2.0-or-later
//! x86 ABI call adapter.
//! Port of `src/guest/abi/adapter.ts` (`X86AbiAdapter`) against the
//! typed call plan (`abi_plan::AbiCallPlan`) and value codecs in
//! `abi_values`: argument entry, argument decoding from
//! register/stack locations, result return through registers, memory,
//! or x87, and leave validation.

use quake_contracts::execution::{
    GuestAddress, GuestCallResult, GuestCallValue, GuestStorage, GuestValueLayout,
};

use crate::abi_plan::{
    build_call_plan, AbiCallPlan, AbiLocation, AbiResult, GuestCallSignature, GuestRegister,
};
use crate::abi_values::{
    argument_bytes, decode_value, encode_argument_value, encode_integer_value, encode_value,
    inferred_layout, value_alignment, value_bytes,
};
use crate::guest_regs::{Architecture, ProcessorState};
use crate::x87::X87Memory;
use crate::x87_returns::{read_x87_return, write_x87_return};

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

/// `registerWidth` in `guest/abi/adapter.ts`.
fn register_width(state: &ProcessorState) -> u32 {
    match state.architecture {
        Architecture::I386 => 32,
        Architecture::X86_64 => 64,
    }
}

/// `#check` in `guest/abi/adapter.ts`: signature, processor, and memory
/// pointer widths must agree.
fn abi_check(state: &ProcessorState, signature: &GuestCallSignature) -> Result<(), String> {
    let word = signature.abi.pointer_bytes();
    if (state.architecture == Architecture::I386) != (word == 4) {
        return Err(
            "ABI, signature, processor, and memory architecture disagree".to_string(),
        );
    }
    Ok(())
}

fn read_register(state: &ProcessorState, register: GuestRegister) -> Result<u64, String> {
    state
        .registers
        .read(machine_register(register), register_width(state) as u8, false)
        .map_err(|error| error.to_string())
}

fn write_register(
    state: &mut ProcessorState,
    register: GuestRegister,
    value: u64,
) -> Result<(), String> {
    state
        .registers
        .write(
            machine_register(register),
            register_width(state) as u8,
            value,
            false,
        )
        .map_err(|error| error.to_string())
}

fn stack_pointer(state: &ProcessorState) -> Result<u64, String> {
    read_register(state, GuestRegister::Rsp)
}

/// Host `GuestMemory.pointer` decoder seam: the guest address space
/// owner decides which raw words are null. The adapter treats the zero
/// word as null and every other word as a guest address in its own
/// space, matching the flat `X87Memory` addressing the CPU engines use.
fn guest_pointer(raw: u64, pointer_bytes: i64) -> Option<GuestAddress> {
    let masked = if pointer_bytes == 4 {
        (raw & 0xffff_ffff) as i64
    } else {
        raw as i64
    };
    if masked == 0 {
        None
    } else {
        Some(GuestAddress {
            address_space: "guest".to_string(),
            byte_offset: masked,
        })
    }
}

fn pointer_decoder(pointer_bytes: i64) -> impl Fn(u64) -> Option<GuestAddress> {
    move |raw| guest_pointer(raw, pointer_bytes)
}

/// `readLocations` in `guest/abi/adapter.ts`.
fn read_locations(
    state: &ProcessorState,
    memory: &dyn X87Memory,
    locations: &[AbiLocation],
    size: usize,
) -> Result<Vec<u8>, String> {
    let mut output = vec![0u8; size];
    let rsp = stack_pointer(state)?;
    for location in locations {
        let (offset, bytes) = match location {
            AbiLocation::Integer { offset, bytes, .. } => (*offset, *bytes),
            AbiLocation::Sse { offset, bytes, .. } => (*offset, *bytes),
            AbiLocation::Stack { offset, bytes, .. } => (*offset, *bytes),
        };
        let offset = usize::try_from(offset).map_err(|_| "ABI value is shorter than its assigned location".to_string())?;
        let bytes = usize::try_from(bytes).map_err(|_| "ABI value is shorter than its assigned location".to_string())?;
        if offset + bytes > size {
            return Err("ABI part exceeds its value".to_string());
        }
        match location {
            AbiLocation::Integer { register, .. } => {
                let value = read_register(state, *register)?;
                let mut raw = value.to_le_bytes().to_vec();
                raw.truncate(bytes);
                output[offset..offset + bytes].copy_from_slice(&raw);
            }
            AbiLocation::Sse { register, .. } => {
                let start = (*register as usize) * 16;
                if start + bytes > state.simd.xmm.len() {
                    return Err("ABI XMM register is unavailable".to_string());
                }
                output[offset..offset + bytes]
                    .copy_from_slice(&state.simd.xmm[start..start + bytes]);
            }
            AbiLocation::Stack { stack_offset, .. } => {
                let address = rsp.wrapping_add(*stack_offset as u64);
                let bytes_read = memory
                    .copy(address, bytes)
                    .map_err(|error| error.to_string())?;
                output[offset..offset + bytes].copy_from_slice(&bytes_read);
            }
        }
    }
    Ok(output)
}

/// `writeLocations` in `guest/abi/adapter.ts`.
fn write_locations(
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    locations: &[AbiLocation],
    bytes: &[u8],
) -> Result<(), String> {
    let rsp = stack_pointer(state)?;
    for location in locations {
        let (offset, len) = match location {
            AbiLocation::Integer { offset, bytes, .. } => (*offset, *bytes),
            AbiLocation::Sse { offset, bytes, .. } => (*offset, *bytes),
            AbiLocation::Stack { offset, bytes, .. } => (*offset, *bytes),
        };
        let offset = usize::try_from(offset).map_err(|_| "ABI value is shorter than its assigned location".to_string())?;
        let len = usize::try_from(len).map_err(|_| "ABI value is shorter than its assigned location".to_string())?;
        let part = bytes
            .get(offset..offset + len)
            .ok_or_else(|| "ABI value is shorter than its assigned location".to_string())?;
        match location {
            AbiLocation::Integer { register, .. } => {
                let mut wide = [0u8; 8];
                wide[..part.len()].copy_from_slice(part);
                write_register(state, *register, u64::from_le_bytes(wide))?;
            }
            AbiLocation::Sse { register, .. } => {
                let start = (*register as usize) * 16;
                if start + part.len() > state.simd.xmm.len() {
                    return Err("ABI XMM register is unavailable".to_string());
                }
                state.simd.xmm[start..start + part.len()].copy_from_slice(part);
            }
            AbiLocation::Stack { stack_offset, .. } => {
                let address = rsp.wrapping_add(*stack_offset as u64);
                memory
                    .write(address, part)
                    .map_err(|error| error.to_string())?;
            }
        }
    }
    Ok(())
}

/// `readScalar` in `guest/abi/adapter.ts`: the single-location fast
/// path, returning `None` when the value must be decoded from bytes.
fn read_scalar(
    state: &ProcessorState,
    memory: &dyn X87Memory,
    layout: &GuestValueLayout,
    locations: &[AbiLocation],
    pointer_bytes: i64,
) -> Result<Option<GuestCallValue>, String> {
    let GuestValueLayout::Scalar { storage } = layout else {
        return Ok(None);
    };
    if locations.len() != 1 || locations[0].offset() != 0 {
        return Ok(None);
    }
    let location = &locations[0];
    if *storage == GuestStorage::Float32 || *storage == GuestStorage::Float64 {
        let expected = if *storage == GuestStorage::Float32 {
            4
        } else {
            8
        };
        if location.bytes() != expected {
            return Ok(None);
        }
        let value = match location {
            AbiLocation::Stack { stack_offset, .. } => {
                let rsp = stack_pointer(state)?;
                let address = rsp.wrapping_add(*stack_offset as u64);
                let bytes = memory
                    .copy(address, expected as usize)
                    .map_err(|error| error.to_string())?;
                if *storage == GuestStorage::Float32 {
                    f32::from_le_bytes(bytes[..4].try_into().unwrap()) as f64
                } else {
                    f64::from_le_bytes(bytes[..8].try_into().unwrap())
                }
            }
            AbiLocation::Sse { register, .. } => {
                let start = (*register as usize) * 16;
                if start + expected as usize > state.simd.xmm.len() {
                    return Err("ABI XMM register is unavailable".to_string());
                }
                let lanes = &state.simd.xmm[start..start + expected as usize];
                if *storage == GuestStorage::Float32 {
                    f32::from_le_bytes(lanes[..4].try_into().unwrap()) as f64
                } else {
                    f64::from_le_bytes(lanes[..8].try_into().unwrap())
                }
            }
            AbiLocation::Integer { .. } => return Ok(None),
        };
        return Ok(Some(if *storage == GuestStorage::Float32 {
            GuestCallValue::Float32(value as f32)
        } else {
            GuestCallValue::Float64(value)
        }));
    }
    if matches!(location, AbiLocation::Sse { .. })
        || ![8, 4, 2, 1].contains(&location.bytes())
    {
        return Ok(None);
    }
    let raw = match location {
        AbiLocation::Integer { register, .. } => read_register(state, *register)?,
        AbiLocation::Stack { stack_offset, .. } => {
            let rsp = stack_pointer(state)?;
            let address = rsp.wrapping_add(*stack_offset as u64);
            let bytes = memory
                .copy(address, location.bytes() as usize)
                .map_err(|error| error.to_string())?;
            let mut wide = [0u8; 8];
            wide[..bytes.len()].copy_from_slice(&bytes);
            u64::from_le_bytes(wide)
        }
        AbiLocation::Sse { .. } => unreachable!(),
    };
    let value = match storage {
        GuestStorage::Int8 => GuestCallValue::Int32(raw as u8 as i8 as i32),
        GuestStorage::Uint8 => GuestCallValue::Uint32(raw as u8 as u32),
        GuestStorage::Int16 => GuestCallValue::Int32(raw as u16 as i16 as i32),
        GuestStorage::Uint16 => GuestCallValue::Uint32(raw as u16 as u32),
        GuestStorage::Int32 => GuestCallValue::Int32(raw as u32 as i32),
        GuestStorage::Uint32 => GuestCallValue::Uint32(raw as u32),
        GuestStorage::Int64 => GuestCallValue::Int64(raw as i64),
        GuestStorage::Uint64 => GuestCallValue::Uint64(raw),
        GuestStorage::Pointer => GuestCallValue::Pointer(guest_pointer(raw, pointer_bytes)),
        GuestStorage::Float32 | GuestStorage::Float64 => unreachable!(),
    };
    Ok(Some(value))
}

impl AbiLocation {
    fn offset(&self) -> i64 {
        match self {
            AbiLocation::Integer { offset, .. } => *offset,
            AbiLocation::Sse { offset, .. } => *offset,
            AbiLocation::Stack { offset, .. } => *offset,
        }
    }

    fn bytes(&self) -> i64 {
        match self {
            AbiLocation::Integer { bytes, .. } => *bytes,
            AbiLocation::Sse { bytes, .. } => *bytes,
            AbiLocation::Stack { bytes, .. } => *bytes,
        }
    }
}

/// `readArgument` in `guest/abi/adapter.ts`.
fn read_argument(
    state: &ProcessorState,
    memory: &dyn X87Memory,
    argument: &crate::abi_plan::AbiArgument,
    pointer_bytes: i64,
) -> Result<GuestCallValue, String> {
    if !argument.indirect {
        if let Some(value) = read_scalar(
            state,
            memory,
            &argument.layout,
            &argument.locations,
            pointer_bytes,
        )? {
            return Ok(value);
        }
        let size = usize::try_from(argument_bytes(&argument.layout, pointer_bytes))
            .map_err(|_| "ABI value is shorter than its assigned location".to_string())?;
        let bytes = read_locations(state, memory, &argument.locations, size)?;
        if let GuestValueLayout::Aggregate { layout } = &argument.layout {
            return Ok(GuestCallValue::Aggregate {
                layout: layout.clone(),
                bytes,
            });
        }
        let value_len = usize::try_from(value_bytes(&argument.layout, pointer_bytes))
            .map_err(|_| "ABI value is shorter than its assigned location".to_string())?;
        return decode_value(
            &argument.layout,
            &bytes[..value_len],
            pointer_bytes,
            &pointer_decoder(pointer_bytes),
        );
    }
    let pointer_layout = GuestValueLayout::Scalar {
        storage: GuestStorage::Pointer,
    };
    let pointer = match read_scalar(
        state,
        memory,
        &pointer_layout,
        &argument.locations,
        pointer_bytes,
    )? {
        Some(value) => value,
        None => {
            let ptr_size = usize::try_from(pointer_bytes)
                .map_err(|_| "ABI value is shorter than its assigned location".to_string())?;
            let bytes = read_locations(state, memory, &argument.locations, ptr_size)?;
            decode_value(
                &pointer_layout,
                &bytes,
                pointer_bytes,
                &pointer_decoder(pointer_bytes),
            )?
        }
    };
    let GuestCallValue::Pointer(Some(address)) = pointer else {
        return Err("Indirect aggregate has a null guest address".to_string());
    };
    let size = usize::try_from(value_bytes(&argument.layout, pointer_bytes))
        .map_err(|_| "ABI value is shorter than its assigned location".to_string())?;
    let bytes = memory
        .copy(address.byte_offset as u64, size)
        .map_err(|error| error.to_string())?;
    if let GuestValueLayout::Aggregate { layout } = &argument.layout {
        return Ok(GuestCallValue::Aggregate {
            layout: layout.clone(),
            bytes,
        });
    }
    decode_value(
        &argument.layout,
        &bytes,
        pointer_bytes,
        &pointer_decoder(pointer_bytes),
    )
}

/// Layouts for one call (`infer` fallback in `enter` / `invokeSteps`).
/// `GuestCallSignature` carries no address space, so the runner layer
/// pairs this with its own module check.
pub fn resolve_call_layouts(
    signature: &GuestCallSignature,
    arguments: &[GuestCallValue],
) -> Result<Vec<GuestValueLayout>, String> {
    if arguments.len() == signature.parameters.len() {
        return Ok(signature.parameters.clone());
    }
    if arguments.len() < signature.parameters.len() {
        return Err("Call argument count differs from signature".to_string());
    }
    Ok(arguments
        .iter()
        .enumerate()
        .map(|(index, value)| {
            signature
                .parameters
                .get(index)
                .cloned()
                .unwrap_or_else(|| inferred_layout(value, signature.variadic))
        })
        .collect())
}

/// `returnBuffer` in `guest/abi/adapter.ts`.
fn return_buffer(
    state: &ProcessorState,
    memory: &dyn X87Memory,
    plan: &AbiCallPlan,
    pointer_bytes: i64,
) -> Result<u64, String> {
    let AbiResult::Memory { pointer, .. } = &plan.result else {
        return Err("Call does not return an aggregate in memory".to_string());
    };
    let value = read_argument(state, memory, pointer, pointer_bytes)?;
    let GuestCallValue::Pointer(Some(address)) = value else {
        return Err("Aggregate return pointer is null".to_string());
    };
    Ok(address.byte_offset as u64)
}

/// `X86AbiAdapter.enter` in `guest/abi/adapter.ts`. Returns the plan
/// so the runner reuses one build for the stack-cleanup check.
pub fn x86_abi_enter(
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    target: u64,
    signature: &GuestCallSignature,
    arguments: &[GuestCallValue],
    return_address: u64,
) -> Result<AbiCallPlan, String> {
    abi_check(state, signature)?;
    let word = signature.abi.pointer_bytes();
    let layouts = resolve_call_layouts(signature, arguments)?;
    let plan = build_call_plan(signature, &layouts)?;
    enum Encoded {
        Raw(u64),
        Bytes(Vec<u8>),
    }
    let mut encoded = Vec::with_capacity(arguments.len());
    for (index, value) in arguments.iter().enumerate() {
        let layout = layouts.get(index).ok_or("Argument layout missing")?;
        let argument = plan.arguments.get(index);
        let fast = argument.is_some_and(|argument| {
            !argument.indirect
                && argument.locations.len() == 1
                && matches!(&argument.locations[0], AbiLocation::Integer { offset: 0, .. })
                && matches!(layout, GuestValueLayout::Scalar { storage } if *storage != GuestStorage::Float32 && *storage != GuestStorage::Float64)
        });
        if fast {
            let raw = encode_integer_value(
                match layout {
                    GuestValueLayout::Scalar { storage } => *storage,
                    GuestValueLayout::Aggregate { .. } => unreachable!(),
                },
                value,
                word,
            )?;
            let widened = match layout {
                GuestValueLayout::Scalar {
                    storage: GuestStorage::Int8,
                } => ((raw as u8 as i8) as i32) as u32 as u64,
                GuestValueLayout::Scalar {
                    storage: GuestStorage::Int16,
                } => ((raw as u16 as i16) as i32) as u32 as u64,
                _ => raw,
            };
            encoded.push(Encoded::Raw(widened));
        } else {
            encoded.push(Encoded::Bytes(encode_argument_value(layout, value, word)?));
        }
    }
    let caller_stack = stack_pointer(state)?;
    let mut temporary_top = caller_stack;
    let reserve = |temporary_top: &mut u64,
                   size: i64,
                   alignment: i64|
     -> Result<u64, String> {
        let size = u64::try_from(size)
            .map_err(|_| "Guest call frame exceeds safe bounds".to_string())?;
        let alignment = u64::try_from(alignment)
            .map_err(|_| "Guest call frame exceeds safe bounds".to_string())?;
        let lowered = temporary_top
            .checked_sub(size)
            .ok_or("Guest call frame exceeds safe bounds".to_string())?;
        *temporary_top = lowered - (lowered % alignment);
        Ok(*temporary_top)
    };
    let output = if let AbiResult::Memory { layout, .. } = &plan.result {
        let size = value_bytes(layout, word);
        let alignment = value_alignment(layout, word).max(16);
        Some(reserve(&mut temporary_top, size, alignment)?)
    } else {
        None
    };
    let mut temporaries = Vec::with_capacity(plan.arguments.len());
    for argument in &plan.arguments {
        if argument.indirect {
            let size = value_bytes(&argument.layout, word);
            temporaries.push(Some(reserve(&mut temporary_top, size, 16)?));
        } else {
            temporaries.push(None);
        }
    }
    let word_i = word;
    let stack_bytes = plan.stack_bytes;
    let frame = temporary_top
        .checked_sub((stack_bytes - word_i) as u64)
        .ok_or("Guest call frame exceeds safe bounds".to_string())?;
    let alignment = u64::try_from(plan.stack_alignment)
        .map_err(|_| "Guest call frame exceeds safe bounds".to_string())?;
    let entry_stack = frame
        .checked_sub(frame % alignment)
        .and_then(|aligned| aligned.checked_sub(word as u64))
        .ok_or("Guest call frame exceeds safe bounds".to_string())?;
    if caller_stack < entry_stack {
        return Err("Guest call frame exceeds safe bounds".to_string());
    }
    let return_bytes: Vec<u8> = if word == 4 {
        ((return_address & 0xffff_ffff) as u32).to_le_bytes().to_vec()
    } else {
        return_address.to_le_bytes().to_vec()
    };
    memory
        .write(entry_stack, &return_bytes)
        .map_err(|error| error.to_string())?;
    write_register(state, GuestRegister::Rsp, entry_stack)?;
    if let (Some(output_address), AbiResult::Memory { layout, .. }) = (output, &plan.result) {
        let zeros = vec![0u8; value_bytes(layout, word) as usize];
        memory
            .write(output_address, &zeros)
            .map_err(|error| error.to_string())?;
        let pointer_layout = GuestValueLayout::Scalar {
            storage: GuestStorage::Pointer,
        };
        let pointer_value = GuestCallValue::Pointer(
            if output_address == 0 {
                None
            } else {
                Some(GuestAddress {
                    address_space: "guest".to_string(),
                    byte_offset: output_address as i64,
                })
            },
        );
        let pointer_bytes_v = encode_value(&pointer_layout, &pointer_value, word)?;
        write_locations(state, memory, &plan.result_pointer_locations(), &pointer_bytes_v)?;
    }
    for (index, argument) in plan.arguments.iter().enumerate() {
        let Some(bytes) = encoded.get(index) else {
            return Err("Argument allocation missing".to_string());
        };
        let temporary = temporaries[index];
        match bytes {
            Encoded::Raw(raw) => {
                let AbiLocation::Integer { register, .. } = &argument.locations[0] else {
                    return Err("Integer argument has no assigned register".to_string());
                };
                write_register(state, *register, *raw)?;
            }
            Encoded::Bytes(bytes) => {
                if let Some(temporary_address) = temporary {
                    memory
                        .write(temporary_address, bytes)
                        .map_err(|error| error.to_string())?;
                    let pointer_layout = GuestValueLayout::Scalar {
                        storage: GuestStorage::Pointer,
                    };
                    let pointer_value = GuestCallValue::Pointer(
                        if temporary_address == 0 {
                            None
                        } else {
                            Some(GuestAddress {
                                address_space: "guest".to_string(),
                                byte_offset: temporary_address as i64,
                            })
                        },
                    );
                    let pointer_bytes_v = encode_value(&pointer_layout, &pointer_value, word)?;
                    write_locations(state, memory, &argument.locations, &pointer_bytes_v)?;
                } else {
                    write_locations(state, memory, &argument.locations, bytes)?;
                }
            }
        }
    }
    if signature.abi == crate::abi_plan::CallAbiKind::LinuxX8664 && signature.variadic {
        write_register(state, GuestRegister::Rax, plan.vector_registers as u64)?;
    }
    state.flags.set(crate::guest_regs::GuestFlag::Direction, false);
    state.instruction_pointer = target;
    Ok(plan)
}

impl AbiCallPlan {
    fn result_pointer_locations(&self) -> Vec<AbiLocation> {
        match &self.result {
            AbiResult::Memory { pointer, .. } => pointer.locations.clone(),
            _ => Vec::new(),
        }
    }
}

/// `X86AbiAdapter.arguments` in `guest/abi/adapter.ts`.
pub fn x86_abi_arguments(
    state: &ProcessorState,
    memory: &dyn X87Memory,
    signature: &GuestCallSignature,
    plan: &AbiCallPlan,
) -> Result<Vec<GuestCallValue>, String> {
    abi_check(state, signature)?;
    let word = signature.abi.pointer_bytes();
    plan.arguments
        .iter()
        .map(|argument| read_argument(state, memory, argument, word))
        .collect()
}

/// `X86AbiAdapter.argument` in `guest/abi/adapter.ts`.
pub fn x86_abi_argument(
    state: &ProcessorState,
    memory: &dyn X87Memory,
    signature: &GuestCallSignature,
    plan: &AbiCallPlan,
    index: usize,
) -> Result<GuestCallValue, String> {
    abi_check(state, signature)?;
    let argument = plan
        .arguments
        .get(index)
        .ok_or("Guest argument index is outside its signature")?;
    read_argument(state, memory, argument, signature.abi.pointer_bytes())
}

/// `X86AbiAdapter.returnValue` in `guest/abi/adapter.ts`.
pub fn x86_abi_return_value(
    state: &mut ProcessorState,
    memory: &dyn X87Memory,
    signature: &GuestCallSignature,
    plan: &AbiCallPlan,
) -> Result<GuestCallResult, String> {
    abi_check(state, signature)?;
    let word = signature.abi.pointer_bytes();
    match &plan.result {
        AbiResult::Void => Ok(GuestCallResult::Void),
        AbiResult::Registers { layout, locations } => {
            if let Some(value) = read_scalar(state, memory, layout, locations, word)? {
                return Ok(GuestCallResult::Value(value));
            }
            let size = usize::try_from(value_bytes(layout, word))
                .map_err(|_| "ABI value is shorter than its assigned location".to_string())?;
            let bytes = read_locations(state, memory, locations, size)?;
            if let GuestValueLayout::Aggregate { layout } = layout {
                Ok(GuestCallResult::Value(GuestCallValue::Aggregate {
                    layout: layout.clone(),
                    bytes,
                }))
            } else {
                decode_value(layout, &bytes, word, &pointer_decoder(word))
                    .map(GuestCallResult::Value)
            }
        }
        AbiResult::Memory { layout, .. } => {
            let raw = read_register(state, GuestRegister::Rax)?;
            let Some(address) = guest_pointer(raw, word) else {
                return Err("ABI address cannot be null".to_string());
            };
            let size = usize::try_from(value_bytes(layout, word))
                .map_err(|_| "ABI value is shorter than its assigned location".to_string())?;
            let bytes = memory
                .copy(address.byte_offset as u64, size)
                .map_err(|error| error.to_string())?;
            if let GuestValueLayout::Aggregate { layout } = layout {
                Ok(GuestCallResult::Value(GuestCallValue::Aggregate {
                    layout: layout.clone(),
                    bytes,
                }))
            } else {
                decode_value(layout, &bytes, word, &pointer_decoder(word))
                    .map(GuestCallResult::Value)
            }
        }
        AbiResult::X87 { storage } => {
            let width = match storage {
                GuestStorage::Float32 => 32,
                GuestStorage::Float64 => 64,
                _ => return Err("x87 result must be floating point".to_string()),
            };
            let value = read_x87_return(&mut state.x87, width)
                .map_err(|error| error.to_string())?;
            // `returnValue` pops st(0): mark the slot empty, advance TOP.
            let top = ((state.x87.status_word >> 11) & 7) as u16;
            state.x87.tag_word |= 3 << (top * 2);
            state.x87.status_word =
                (state.x87.status_word & !0x3800) | ((((top + 1) & 7) as u16) << 11);
            Ok(GuestCallResult::Value(if *storage == GuestStorage::Float32 {
                GuestCallValue::Float32(value as f32)
            } else {
                GuestCallValue::Float64(value)
            }))
        }
    }
}

/// `X86AbiAdapter.leave` in `guest/abi/adapter.ts`.
pub fn x86_abi_leave(
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    signature: &GuestCallSignature,
    plan: &AbiCallPlan,
    result: &GuestCallResult,
) -> Result<(), String> {
    abi_check(state, signature)?;
    let word = signature.abi.pointer_bytes();
    let entry_stack = stack_pointer(state)?;
    let return_bytes = memory
        .copy(entry_stack, word as usize)
        .map_err(|error| error.to_string())?;
    let address = if word == 8 {
        u64::from_le_bytes(return_bytes[..8].try_into().unwrap())
    } else {
        u64::from(u32::from_le_bytes(
            return_bytes[..4].try_into().unwrap(),
        ))
    };
    if address == 0 {
        return Err("Guest return address is null".to_string());
    }
    match &plan.result {
        AbiResult::Void => {
            if *result != GuestCallResult::Void {
                return Err("Void callback returned a value".to_string());
            }
        }
        AbiResult::X87 { storage } => {
            let GuestCallResult::Value(value) = result else {
                return Err("Nonvoid callback did not return a value".to_string());
            };
            let float = match value {
                GuestCallValue::Float32(value) => *value as f64,
                GuestCallValue::Float64(value) => *value,
                _ => return Err("x87 callback result must be floating point".to_string()),
            };
            let width = match storage {
                GuestStorage::Float32 => 32,
                GuestStorage::Float64 => 64,
                _ => unreachable!(),
            };
            write_x87_return(&mut state.x87, float, width)
                .map_err(|error| error.to_string())?;
        }
        AbiResult::Registers { layout, locations } => {
            let GuestCallResult::Value(value) = result else {
                return Err("Nonvoid callback did not return a value".to_string());
            };
            let fast = locations.len() == 1
                && matches!(&locations[0], AbiLocation::Integer { offset: 0, .. })
                && matches!(layout, GuestValueLayout::Scalar { storage } if *storage != GuestStorage::Float32 && *storage != GuestStorage::Float64);
            if fast {
                let AbiLocation::Integer { register, .. } = &locations[0] else {
                    unreachable!()
                };
                let raw = encode_integer_value(
                    match layout {
                        GuestValueLayout::Scalar { storage } => *storage,
                        GuestValueLayout::Aggregate { .. } => unreachable!(),
                    },
                    value,
                    word,
                )?;
                write_register(state, *register, raw)?;
            } else {
                let bytes = encode_value(layout, value, word)?;
                write_locations(state, memory, locations, &bytes)?;
            }
        }
        AbiResult::Memory { layout, .. } => {
            let GuestCallResult::Value(value) = result else {
                return Err("Nonvoid callback did not return a value".to_string());
            };
            let bytes = encode_value(layout, value, word)?;
            let destination = return_buffer(state, memory, plan, word)?;
            memory
                .write(destination, &bytes)
                .map_err(|error| error.to_string())?;
            write_register(state, GuestRegister::Rax, destination)?;
        }
    }
    let next = entry_stack.wrapping_add(word as u64 + plan.callee_pop_bytes as u64);
    write_register(state, GuestRegister::Rsp, next)?;
    state.instruction_pointer = address;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi_plan::{CallAbiKind, I386Call};
    use crate::guest_regs::{
        create_guest_processor_state, Architecture, ProcessorInitialState,
    };
    use crate::memory::GuestMemory;

    fn processor(architecture: Architecture, stack: u64) -> ProcessorState {
        create_guest_processor_state(ProcessorInitialState {
            architecture,
            instruction_pointer: 0x1000,
            stack_pointer: stack,
            flags: 0x202 | 0x400,
            x87_control_word: 0x37f,
            mxcsr: 0x1f80,
            mxcsr_mask: 0xffff,
        })
        .unwrap()
    }

    fn scalar(storage: GuestStorage) -> GuestValueLayout {
        GuestValueLayout::Scalar { storage }
    }

    #[test]
    fn adapter_shape_compiles() {
        assert!(argument_bytes(
            &GuestValueLayout::Scalar { storage: quake_contracts::execution::GuestStorage::Int32 },
            4
        ) >= 4);
    }

    #[test]
    fn cdecl_stack_argument_and_leave_roundtrip() {
        // `enter` places the int32 at [rsp+4]; `arguments` reads it back;
        // `leave` writes the result to eax and jumps to the return site.
        let signature = GuestCallSignature {
            abi: CallAbiKind::WindowsI386 {
                call: I386Call::Cdecl,
            },
            parameters: vec![scalar(GuestStorage::Int32)],
            result: Some(scalar(GuestStorage::Int32)),
            variadic: false,
        };
        let mut state = processor(Architecture::I386, 0x8000);
        let mut memory = GuestMemory::new(0x10000);
        let plan = x86_abi_enter(
            &mut state,
            &mut memory,
            0x1000,
            &signature,
            &[GuestCallValue::Int32(41)],
            0x2000,
        )
        .unwrap();
        assert_eq!(state.instruction_pointer, 0x1000);
        let entry = stack_pointer(&state).unwrap();
        let at = memory.copy(entry, 8).unwrap();
        assert_eq!(u32::from_le_bytes(at[0..4].try_into().unwrap()), 0x2000);
        assert_eq!(i32::from_le_bytes(at[4..8].try_into().unwrap()), 41);
        assert_eq!(
            x86_abi_arguments(&state, &memory, &signature, &plan).unwrap(),
            vec![GuestCallValue::Int32(41)]
        );
        assert_eq!(
            x86_abi_argument(&state, &memory, &signature, &plan, 0).unwrap(),
            GuestCallValue::Int32(41)
        );
        assert!(x86_abi_argument(&state, &memory, &signature, &plan, 5).is_err());
        // Simulate the guest return: result in eax, ip at the return site.
        write_register(&mut state, GuestRegister::Rax, 42).unwrap();
        state.instruction_pointer = 0x2000;
        let result = x86_abi_return_value(&mut state, &memory, &signature, &plan).unwrap();
        assert_eq!(result, GuestCallResult::Value(GuestCallValue::Int32(42)));
        x86_abi_leave(
            &mut state,
            &mut memory,
            &signature,
            &plan,
            &GuestCallResult::Value(GuestCallValue::Int32(7)),
        )
        .unwrap();
        assert_eq!(
            read_register(&state, GuestRegister::Rax).unwrap(),
            7,
            "leave writes the host result"
        );
        assert_eq!(state.instruction_pointer, 0x2000);
        assert_eq!(
            stack_pointer(&state).unwrap(),
            entry + 4,
            "cdecl leave pops the return address"
        );
        assert!(x86_abi_leave(
            &mut state,
            &mut memory,
            &signature,
            &plan,
            &GuestCallResult::Void,
        )
        .is_err());
    }

    #[test]
    fn systemv_float_argument_uses_xmm() {
        // A System V double argument arrives in xmm0; `enter` writes it
        // and `arguments` decodes it.
        let signature = GuestCallSignature {
            abi: CallAbiKind::LinuxX8664,
            parameters: vec![scalar(GuestStorage::Float64)],
            result: Some(scalar(GuestStorage::Float64)),
            variadic: false,
        };
        let mut state = processor(Architecture::X86_64, 0x8000);
        let mut memory = GuestMemory::new(0x10000);
        let plan = x86_abi_enter(
            &mut state,
            &mut memory,
            0x1000,
            &signature,
            &[GuestCallValue::Float64(2.5)],
            0x2000,
        )
        .unwrap();
        assert_eq!(state.simd.xmm[0..8], 2.5f64.to_le_bytes());
        assert_eq!(
            x86_abi_arguments(&state, &memory, &signature, &plan).unwrap(),
            vec![GuestCallValue::Float64(2.5)]
        );
    }

    #[test]
    fn small_signed_integers_sign_extend_on_enter() {
        // `enter` widens int8/int16 to 32 bits in their register, matching
        // the TS integer fast path.
        let signature = GuestCallSignature {
            abi: CallAbiKind::LinuxI386,
            parameters: vec![scalar(GuestStorage::Int8)],
            result: None,
            variadic: false,
        };
        let mut state = processor(Architecture::I386, 0x8000);
        let mut memory = GuestMemory::new(0x10000);
        let plan = x86_abi_enter(
            &mut state,
            &mut memory,
            0x1000,
            &signature,
            &[GuestCallValue::Int32(-2)],
            0x2000,
        )
        .unwrap();
        // linux-i386 passes it on the stack: int8 sign-extends to 4 bytes.
        let entry = stack_pointer(&state).unwrap();
        let at = memory.copy(entry + 4, 4).unwrap();
        assert_eq!(at, vec![0xfe, 0xff, 0xff, 0xff]);
        let _ = plan;
        let windows = GuestCallSignature {
            abi: CallAbiKind::WindowsI386 {
                call: I386Call::Fastcall,
            },
            parameters: vec![scalar(GuestStorage::Int8)],
            result: None,
            variadic: false,
        };
        let mut state = processor(Architecture::I386, 0x8000);
        let mut memory = GuestMemory::new(0x10000);
        x86_abi_enter(
            &mut state,
            &mut memory,
            0x1000,
            &windows,
            &[GuestCallValue::Int32(-2)],
            0x2000,
        )
        .unwrap();
        assert_eq!(
            state
                .registers
                .read(crate::guest_regs::Register::Rcx, 32, false)
                .unwrap(),
            0xffff_fffe
        );
    }

    #[test]
    fn x87_return_roundtrip() {
        let signature = GuestCallSignature {
            abi: CallAbiKind::LinuxI386,
            parameters: vec![],
            result: Some(scalar(GuestStorage::Float32)),
            variadic: false,
        };
        let mut state = processor(Architecture::I386, 0x8000);
        let mut memory = GuestMemory::new(0x10000);
        let plan = x86_abi_enter(&mut state, &mut memory, 0x1000, &signature, &[], 0x2000).unwrap();
        write_x87_return(&mut state.x87, 1.5, 32).unwrap();
        let result = x86_abi_return_value(&mut state, &memory, &signature, &plan).unwrap();
        assert_eq!(result, GuestCallResult::Value(GuestCallValue::Float32(1.5)));
    }
}


