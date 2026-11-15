// SPDX-License-Identifier: GPL-2.0-or-later
//! Generic i386 interpreter driver (the `I386Cpu` run loop + prefetch cache).
//! Port of `src/guest/x86/cpu.ts` (`I386Cpu`): the run loop drains retained
//! predecoded steps (from `I386Fast`) while they remain valid, executes every
//! other instruction once through the generic interpreter (`executeOne` +
//! operand helpers), and maps every exit onto `Execution`
//! (`GuestExecutionStop`).
//!
//! The interpreter fetches instruction bytes through a live-memory window
//! (up to 15 bytes at a time) with retained-byte prefetch replay, mirroring
//! `X86Decoder.byte()` laziness; decode errors surface as the same stops the
//! TS decoder's throws produce.
//!
//! The `GuestCallbackTable` (host callbacks with signatures, async resources)
//! is a separate phase: this driver accepts an optional
//! `host_call(address) -> bool` predicate for the host-call stop only
//! (mutually exclusive with callbacks, as in TS).

use crate::guest_regs::{Architecture, GuestFlag, ProcessorState, Register};
use crate::x86_alu::{
    alu, condition, result_flags, shift, signed_multiply, AluOperation, Flags as AluFlags,
    ShiftOperation,
};
use crate::x86_decode::{Prefixes, Repeat, Segment, X86DecodeError, X86Decoder, X86OperandKind};
use crate::x86_fast::{
    FastError, I386Fast, NumericInstruction, NumericOperand, NumericOutcome, NumericTransport,
};
use crate::x87::{Access, MemoryFaultInfo, X87Error, X87Memory};
use std::collections::HashMap;

/// Errors the generic interpreter can produce (`GuestMemoryFault`,
/// `X86ProcessorFault`, `UnsupportedX86Instruction`; anything else in TS
/// propagates as a naked throw and is unrepresentable here).
#[derive(Debug, Clone)]
pub enum CpuError {
    Memory(MemoryFaultInfo),
    Processor {
        vector: u8,
        error_code: Option<u64>,
        detail: String,
    },
    Unsupported(String),
}

impl CpuError {
    fn processor(vector: u8, detail: impl Into<String>) -> Self {
        Self::Processor {
            vector,
            error_code: None,
            detail: detail.into(),
        }
    }

    fn processor_with_code(vector: u8, error_code: u64, detail: impl Into<String>) -> Self {
        Self::Processor {
            vector,
            error_code: Some(error_code),
            detail: detail.into(),
        }
    }
}

/// One run stop (`GuestExecutionStop`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Execution {
    Budget {
        instructions: u64,
    },
    Return {
        instructions: u64,
        address: u64,
    },
    HostCall {
        instructions: u64,
        address: u64,
    },
    Halt {
        instructions: u64,
        address: u64,
    },
    MemoryException {
        instructions: u64,
        fault: MemoryFaultInfo,
        detail: String,
    },
    ProcessorException {
        instructions: u64,
        vector: u8,
        error_code: Option<u64>,
        instruction: u64,
        detail: String,
    },
    Unsupported {
        instructions: u64,
        address: u64,
        bytes: Vec<u8>,
        detail: String,
    },
}

/// Retained executable bytes at one linear address (decode cache entry).
#[derive(Debug, Clone)]
pub struct Retained {
    pub address: u64,
    pub bytes: Vec<u8>,
}

/// `I386Cpu`: the generic interpreter + retained-instruction driver.
#[derive(Debug, Default)]
pub struct I386Cpu {
    retained: HashMap<u64, Retained>,
    decode_cache_clears: u64,
    fast: bool,
}

impl I386Cpu {
    /// `new(fast)` models the TS constructor over the i386 state (validation
    /// of the architecture is `check`).
    pub fn new(fast: bool) -> Self {
        Self {
            retained: HashMap::new(),
            decode_cache_clears: 0,
            fast,
        }
    }

    /// TS `I386Cpu` constructor validation (architecture; the 32-bit guest
    /// address space is this driver's contract).
    pub fn check(state: &ProcessorState) -> Result<(), &'static str> {
        if state.architecture != Architecture::I386 {
            return Err("I386Cpu requires i386 state and a 32-bit guest address space");
        }
        Ok(())
    }

    /// Decode-cache discard counter (`decodeCacheClears`).
    pub fn decode_cache_clears(&self) -> u64 {
        self.decode_cache_clears
    }

    fn flat(state: &ProcessorState) -> bool {
        [
            state.segments.cs,
            state.segments.ds,
            state.segments.es,
            state.segments.ss,
            state.segments.fs,
            state.segments.gs,
        ]
        .iter()
        .all(|s| s.base == 0 && s.limit == 0xffff_ffff)
    }

    fn retain(&mut self, linear: u64, address: u64, bytes: Vec<u8>) {
        if self.retained.len() >= 262_144 {
            self.retained.clear();
            self.decode_cache_clears += 1;
        }
        if !bytes.is_empty() {
            self.retained.insert(linear, Retained { address, bytes });
        }
    }

    /// `run(options)`: drain fast steps, execute generic instructions, and
    /// map every exit onto `Execution`.
    pub fn run(
        &mut self,
        state: &mut ProcessorState,
        budget: u64,
        return_address: Option<u64>,
        memory: &mut dyn X87Memory,
        numeric: &dyn NumericTransport,
        host_call: Option<&dyn Fn(u64) -> bool>,
    ) -> Execution {
        let mut instructions: u64 = 0;
        let mut ip: u64 = state.instruction_pointer;
        let use_fast = self.fast && I386Fast::is_eligible(state.architecture) && Self::flat(state);
        // TS `returnOffset`: a return byteOffset beyond the 32-bit address
        // space never matches in the fast path (`ip === -1` is impossible).
        let return_offset: i64 = match return_address {
            Some(offset) if offset <= 0xffff_ffff => offset as i64,
            _ => -1,
        };
        while instructions < budget {
            if use_fast && ip <= 0xffff_ffff {
                while instructions < budget {
                    let Some(entry) = self.retained.get(&ip).cloned() else {
                        break;
                    };
                    let valid = memory
                        .copy(entry.address, entry.bytes.len())
                        .is_ok_and(|live| live == entry.bytes);
                    if !valid {
                        self.retained.remove(&ip);
                        break;
                    }
                    if ip as i64 == return_offset {
                        state.instruction_pointer = ip;
                        return Execution::Return {
                            instructions,
                            address: entry.address,
                        };
                    }
                    let Some(step) = I386Fast::new().build(&entry.bytes, ip as u32) else {
                        break;
                    };
                    if let Some(call) = host_call {
                        state.instruction_pointer = ip;
                        if call(entry.address) {
                            return Execution::HostCall {
                                instructions,
                                address: entry.address,
                            };
                        }
                    }
                    let next_ip = ip.wrapping_add(entry.bytes.len() as u64);
                    match I386Fast::new().execute(&step, state, memory, numeric, next_ip as u32) {
                        Ok(next) => {
                            ip = next as u64;
                            instructions += 1;
                        }
                        Err(error) => {
                            state.instruction_pointer = ip;
                            let converted = fast_error_to_memory(&error);
                            return self.stop_for(
                                &converted,
                                ip,
                                state.segments.cs.base,
                                Some(&entry.bytes),
                                None,
                                instructions,
                            );
                        }
                    }
                }
                state.instruction_pointer = ip;
                if instructions >= budget {
                    break;
                }
            }
            // Generic single-instruction execution (one `run` iteration).
            let original_ip = ip;
            match self.generic_step(
                state,
                memory,
                numeric,
                original_ip,
                return_address,
                host_call,
                instructions,
            ) {
                StepOutcome::Stop(stop) => return stop,
                StepOutcome::Step {
                    next_ip,
                    address,
                    halted,
                } => {
                    ip = next_ip;
                    instructions += 1;
                    state.instruction_pointer = ip;
                    if halted {
                        return Execution::Halt {
                            instructions,
                            address,
                        };
                    }
                }
            }
        }
        Execution::Budget { instructions }
    }

    /// One generic-path instruction (mirrors the TS generic block).
    #[allow(clippy::too_many_arguments)]
    fn generic_step(
        &mut self,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        numeric: &dyn NumericTransport,
        original_ip: u64,
        return_address: Option<u64>,
        host_call: Option<&dyn Fn(u64) -> bool>,
        instructions: u64,
    ) -> StepOutcome {
        // `linear = asUintN(32, cs.base + originalIP)`.
        let linear = state.segments.cs.base.wrapping_add(original_ip) & 0xffff_ffff;
        let mut entry = self.retained.get(&linear).cloned();
        if let Some(ref valid_entry) = entry {
            let valid = memory
                .copy(valid_entry.address, valid_entry.bytes.len())
                .is_ok_and(|live| live == valid_entry.bytes);
            if !valid {
                self.retained.remove(&linear);
                entry = None;
            }
        }
        let address = match &entry {
            Some(retained) => retained.address,
            None => {
                if linear == 0 {
                    let fault = MemoryFaultInfo::null(Access::Execute, 1);
                    return StepOutcome::Stop(Execution::MemoryException {
                        instructions,
                        detail: fault.detail(),
                        fault,
                    });
                }
                linear
            }
        };
        if return_address.is_some_and(|offset| address == offset) {
            return StepOutcome::Stop(Execution::Return {
                instructions,
                address,
            });
        }
        if let Some(call) = host_call {
            if call(address) {
                return StepOutcome::Stop(Execution::HostCall {
                    instructions,
                    address,
                });
            }
        }
        // Taken after the host-call hook (can run nested guest calls).
        let checkpoint = state.registers.checkpoint();
        let flags_snapshot = state.flags.value();
        let window = fetch_window(memory, linear);
        let mut decoder =
            X86Decoder::new(&window, original_ip, state.segments.cs.limit, original_ip)
                .with_prefetched(entry.as_ref().map(|e| e.bytes.as_slice()));
        let halted = match execute_one(&mut decoder, state, memory, numeric) {
            Ok(halted) => halted,
            Err(error) => {
                state
                    .registers
                    .restore(&checkpoint)
                    .expect("checkpoint restore infallible");
                state.flags.set_value(flags_snapshot);
                state.instruction_pointer = original_ip;
                let cursor = decoder.cursor();
                let bytes = decoder.consumed_bytes();
                let stop = self.stop_for(
                    &error,
                    original_ip,
                    state.segments.cs.base,
                    Some(&bytes),
                    Some(cursor),
                    instructions,
                );
                if matches!(error, CpuError::Processor { vector: 3 | 4, .. }) {
                    state.instruction_pointer = cursor;
                }
                return StepOutcome::Stop(stop);
            }
        };
        state.instruction_pointer = decoder.cursor();
        let bytes = decoder.consumed_bytes();
        if entry.is_none() && memory.copy(linear, bytes.len()).is_ok() {
            self.retain(linear, address, bytes);
        }
        let next_ip = decoder.cursor();
        StepOutcome::Step {
            next_ip,
            address,
            halted,
        }
    }

    /// Map an error onto `Execution` (`stopFor`). `decoder_cursor` is `Some`
    /// on the generic path (vector 3/4 then counts the instruction and the
    /// cursor is its IP); it is `None` on the fast path.
    fn stop_for(
        &self,
        error: &CpuError,
        original_ip: u64,
        cs_base: u64,
        bytes: Option<&[u8]>,
        decoder_cursor: Option<u64>,
        instructions: u64,
    ) -> Execution {
        let instruction_address = cs_base.wrapping_add(original_ip) & 0xffff_ffff;
        match error {
            CpuError::Memory(fault) => Execution::MemoryException {
                instructions,
                detail: fault.detail(),
                fault: fault.clone(),
            },
            CpuError::Processor {
                vector,
                error_code,
                detail,
            } => Execution::ProcessorException {
                instructions: if decoder_cursor.is_some() && (*vector == 3 || *vector == 4) {
                    instructions + 1
                } else {
                    instructions
                },
                vector: *vector,
                error_code: *error_code,
                instruction: instruction_address,
                detail: detail.clone(),
            },
            CpuError::Unsupported(detail) => Execution::Unsupported {
                instructions,
                address: instruction_address,
                bytes: bytes.map(|b| b.to_vec()).unwrap_or_default(),
                detail: detail.clone(),
            },
        }
    }
}

/// Result of one generic-path step.
enum StepOutcome {
    Stop(Execution),
    Step {
        next_ip: u64,
        address: u64,
        halted: bool,
    },
}

/// Convert a fast-step error onto a generic error (`stopFor` input).
fn fast_error_to_memory(error: &FastError) -> CpuError {
    match error {
        FastError::Fault { vector, detail } => CpuError::Processor {
            vector: *vector,
            error_code: None,
            detail: (*detail).to_string(),
        },
        FastError::Unsupported(detail) => CpuError::Unsupported((*detail).to_string()),
        FastError::Memory(error) => match error {
            X87Error::MemoryFault(info) => CpuError::Memory(info.clone()),
            other => CpuError::Unsupported(other.to_string()),
        },
        FastError::Numeric(error) => match error {
            X87Error::MemoryFault(info) => CpuError::Memory(info.clone()),
            X87Error::DeferredException | X87Error::PendingException => CpuError::Processor {
                vector: 16,
                error_code: None,
                detail: "Pending x87 floating-point exception".to_string(),
            },
            other => CpuError::Unsupported(other.to_string()),
        },
    }
}

/// Convert a generic memory-engine error onto a CPU error.
fn memory_to_cpu(error: X87Error) -> CpuError {
    match error {
        X87Error::MemoryFault(info) => CpuError::Memory(info),
        other => CpuError::Unsupported(other.to_string()),
    }
}

/// Convert a decode error onto a CPU error (`X86DecodeError` → `CpuError`).
/// `cursor` is the decoder cursor at the failure (fetch address for
/// `OutOfBounds`; TS `fetchByte` faults the byte it failed to read).
fn decode_cpu(error: X86DecodeError, cs_base: u64, cursor: u64) -> CpuError {
    match error {
        X86DecodeError::ProcessorFault {
            vector,
            detail,
            error_code,
        } => CpuError::Processor {
            vector,
            error_code,
            detail: detail.to_string(),
        },
        X86DecodeError::OutOfBounds => {
            let address = cs_base.wrapping_add(cursor) & 0xffff_ffff;
            let reason = if address == 0 {
                "null is not a mapped address"
            } else {
                "range includes unmapped bytes"
            };
            CpuError::Memory(MemoryFaultInfo {
                access: Access::Execute,
                address,
                byte_length: 1,
                reason,
            })
        }
        X86DecodeError::Unsupported(detail) => CpuError::Unsupported(detail.to_string()),
    }
}

/// Run a decoder call, converting a decode error at the current cursor.
macro_rules! decode {
    ($decoder:expr, $state:expr, $call:expr) => {
        match $call {
            Ok(value) => value,
            Err(error) => {
                return Err(crate::x86_cpu::decode_cpu(
                    error,
                    $state.segments.cs.base,
                    $decoder.cursor(),
                ));
            }
        }
    };
}

/// Live fetch window for one instruction: up to 15 bytes at `linear`. The
/// decoder faults `OutOfBounds` when it runs past the window, mirroring TS
/// lazy `fetchByte` faults (which fault only at the first unmapped byte).
/// When a full 15-byte copy fails, bisect for the largest contiguous mapped
/// prefix (memory ranges give monotone success).
fn fetch_window(memory: &dyn X87Memory, linear: u64) -> Vec<u8> {
    if let Ok(bytes) = memory.copy(linear, 15) {
        return bytes;
    }
    // `copy(linear, 15)` is known bad; binary-search the mapped prefix.
    let mut good = 0usize;
    let mut bad = 15usize;
    while good + 1 < bad {
        let middle = (good + bad) / 2;
        if memory.copy(linear, middle).is_ok() {
            good = middle;
        } else {
            bad = middle;
        }
    }
    memory.copy(linear, good).unwrap_or_default()
}

/// `registerOperand` index → register (`index` 0..=7; `None` if invalid).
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
        _ => None,
    }
}

/// `registerValue`: decoder-time register read at decode width.
fn register_value(state: &ProcessorState, index: u8, width: u32) -> u64 {
    register_of(index)
        .and_then(|register| state.registers.read(register, width as u8, false).ok())
        .unwrap_or(0)
}

/// `registers.read` for a `registerOperand`-style index. High-byte aliases
/// (`index` 4..=7 at width 8) map to the low register's upper byte; direct
/// high-byte reads (`index` 0..=3) keep their index.
fn reg_read(
    state: &ProcessorState,
    index: u8,
    width: u8,
    high_byte: bool,
) -> Result<u64, CpuError> {
    let actual = if high_byte && index >= 4 {
        index - 4
    } else {
        index
    };
    let Some(register) = register_of(actual) else {
        return Err(CpuError::Unsupported(format!(
            "Invalid i386 register index {index}"
        )));
    };
    state
        .registers
        .read(register, width, high_byte)
        .map_err(|error| CpuError::Unsupported(error.to_string()))
}

/// `registers.write` for a `registerOperand`-style index.
fn reg_write(
    state: &mut ProcessorState,
    index: u8,
    width: u8,
    value: u64,
    high_byte: bool,
) -> Result<(), CpuError> {
    let actual = if high_byte && index >= 4 {
        index - 4
    } else {
        index
    };
    let Some(register) = register_of(actual) else {
        return Err(CpuError::Unsupported(format!(
            "Invalid i386 register index {index}"
        )));
    };
    state
        .registers
        .write(register, width, value, high_byte)
        .map_err(|error| CpuError::Unsupported(error.to_string()))
}

/// A decoded register operand as an operand kind.
fn kind_of(operand: &crate::x86_decode::X86Operand) -> X86OperandKind {
    X86OperandKind::Register {
        index: operand.index,
        high_byte: operand.high_byte,
    }
}

/// `arithmeticOperation` (0..=7).
fn arithmetic_operation(index: u8) -> AluOperation {
    match index {
        0 => AluOperation::Add,
        1 => AluOperation::Or,
        2 => AluOperation::Adc,
        3 => AluOperation::Sbb,
        4 => AluOperation::And,
        5 => AluOperation::Sub,
        6 => AluOperation::Xor,
        _ => AluOperation::Cmp,
    }
}

/// `shiftOperation` (0..=7).
fn shift_operation(index: u8) -> ShiftOperation {
    match index {
        0 => ShiftOperation::Rol,
        1 => ShiftOperation::Ror,
        2 => ShiftOperation::Rcl,
        3 => ShiftOperation::Rcr,
        5 => ShiftOperation::Shr,
        7 => ShiftOperation::Sar,
        _ => ShiftOperation::Shl,
    }
}

/// Mask a value to its operand width (`asUintN(width, ...)`).
fn mask(width: u32, value: u64) -> u64 {
    value
        & if width >= 64 {
            u64::MAX
        } else {
            (1u64 << width) - 1
        }
}

/// Sign-extend from `width` bits (`asIntN(width, ...)` as `u64` bits).
fn sign_extend(width: u32, value: u64) -> u64 {
    let shift = 64 - width;
    (((value << shift) as i64) >> shift) as u64
}

/// The arithmetic module's flag model shares one low word with the
/// processor flags register (the TS `shift`/`alu` take the register file).
fn bridge_alu(
    state: &mut ProcessorState,
    operation: AluOperation,
    width: u32,
    left: u64,
    right: u64,
) -> u64 {
    let mut flags = AluFlags::new(state.flags.low_word() as u64);
    let result = alu(operation, width, left, right, &mut flags);
    state.flags.write_low_word(flags.value as u32);
    result
}

fn bridge_shift(
    state: &mut ProcessorState,
    operation: ShiftOperation,
    width: u32,
    value: u64,
    count: u32,
) -> u64 {
    let mut flags = AluFlags::new(state.flags.low_word() as u64);
    let result = shift(operation, width, value, count, &mut flags);
    state.flags.write_low_word(flags.value as u32);
    result
}

fn bridge_imul(state: &mut ProcessorState, width: u32, left: u64, right: u64) -> u64 {
    let mut flags = AluFlags::new(state.flags.low_word() as u64);
    let result = signed_multiply(width, left, right, &mut flags);
    state.flags.write_low_word(flags.value as u32);
    result
}

fn bridge_condition(state: &ProcessorState, code: u8) -> Result<bool, CpuError> {
    let flags = AluFlags::new(state.flags.low_word() as u64);
    condition(code, &flags).map_err(CpuError::Unsupported)
}

/// `bridge resultFlags` (AAM/AAD): ZF/SF/PF from the masked value.
fn bridge_result_flags(state: &mut ProcessorState, width: u32, value: u64) {
    let mut flags = AluFlags::new(state.flags.low_word() as u64);
    result_flags(width, value, &mut flags);
    state.flags.write_low_word(flags.value as u32);
}

/// Segment of a `Segment` selector: the guest segment and its TS name.
fn segment_of(
    state: &ProcessorState,
    segment: Segment,
) -> (&crate::guest_regs::Segment, &'static str) {
    match segment {
        Segment::Es => (&state.segments.es, "es"),
        Segment::Cs => (&state.segments.cs, "cs"),
        Segment::Ss => (&state.segments.ss, "ss"),
        Segment::Ds => (&state.segments.ds, "ds"),
        Segment::Fs => (&state.segments.fs, "fs"),
        Segment::Gs => (&state.segments.gs, "gs"),
    }
}

/// Segment register by group index (`#segment`); invalid encodings fault.
fn segment_of_index(
    state: &ProcessorState,
    index: u8,
) -> Result<(&crate::guest_regs::Segment, &'static str), CpuError> {
    match index {
        0 => Ok((&state.segments.es, "es")),
        1 => Ok((&state.segments.cs, "cs")),
        2 => Ok((&state.segments.ss, "ss")),
        3 => Ok((&state.segments.ds, "ds")),
        4 => Ok((&state.segments.fs, "fs")),
        5 => Ok((&state.segments.gs, "gs")),
        _ => Err(CpuError::processor(6, "Invalid segment register encoding")),
    }
}

/// `decoder.address(operand, widthBytes, access)`: segment-limit check then
/// `guestAddress` (null → fault), returning the wrapped linear address.
fn operand_address(
    state: &ProcessorState,
    operand: &X86OperandKind,
    width_bytes: u64,
    access: Access,
) -> Result<u64, CpuError> {
    let X86OperandKind::Memory {
        offset, segment, ..
    } = operand
    else {
        unreachable!("operand_address requires a memory operand")
    };
    let (seg, name) = segment_of(state, *segment);
    if offset + width_bytes - 1 > seg.limit {
        return Err(CpuError::processor_with_code(
            if *segment == Segment::Ss { 12 } else { 13 },
            0,
            format!("{name} segment limit exceeded"),
        ));
    }
    let linear = seg.base.wrapping_add(*offset) & 0xffff_ffff;
    if linear == 0 {
        return Err(CpuError::Memory(MemoryFaultInfo::null(access, width_bytes)));
    }
    Ok(linear)
}

/// `decoder.read(operand, width)`.
fn read_operand(
    state: &ProcessorState,
    memory: &dyn X87Memory,
    operand: &X86OperandKind,
    width: u32,
) -> Result<u64, CpuError> {
    match operand {
        X86OperandKind::Register { index, high_byte } => {
            reg_read(state, *index, width as u8, *high_byte)
        }
        X86OperandKind::Memory { .. } => {
            let address = operand_address(state, operand, (width / 8) as u64, Access::Read)?;
            let bytes = memory
                .copy(address, (width / 8) as usize)
                .map_err(memory_to_cpu)?;
            let mut buffer = [0u8; 4];
            buffer[..(width / 8) as usize].copy_from_slice(&bytes);
            Ok(u32::from_le_bytes(buffer) as u64)
        }
    }
}

/// `decoder.write(operand, width, value)` (value normalized to width).
fn write_operand(
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    operand: &X86OperandKind,
    width: u32,
    value: u64,
) -> Result<(), CpuError> {
    match operand {
        X86OperandKind::Register { index, high_byte } => {
            reg_write(state, *index, width as u8, value, *high_byte)
        }
        X86OperandKind::Memory { .. } => {
            let address = operand_address(state, operand, (width / 8) as u64, Access::Write)?;
            let bytes = mask(width, value).to_le_bytes();
            memory
                .write(address, &bytes[..(width / 8) as usize])
                .map_err(memory_to_cpu)
        }
    }
}

/// `decoder.checkWrite(operand, width)`: faults (as write) when the range is
/// not writable. The flat copy probe is byte-identical for permission-agnostic
/// memory; the reported access is rewritten to write (TS `memory.check`).
fn check_write(
    state: &ProcessorState,
    memory: &dyn X87Memory,
    operand: &X86OperandKind,
    width: u32,
) -> Result<(), CpuError> {
    if matches!(operand, X86OperandKind::Register { .. }) {
        return Ok(());
    }
    let address = operand_address(state, operand, (width / 8) as u64, Access::Write)?;
    memory
        .copy(address, (width / 8) as usize)
        .map_err(|error| match error {
            X87Error::MemoryFault(mut info) => {
                info.access = Access::Write;
                CpuError::Memory(info)
            }
            other => memory_to_cpu(other),
        })?;
    Ok(())
}

/// A whole-range write check (`memory.check(address(operand, len, "write"),
/// len, "write")`); returns the checked address.
fn check_write_range(
    state: &ProcessorState,
    memory: &dyn X87Memory,
    operand: &X86OperandKind,
    byte_length: u64,
) -> Result<u64, CpuError> {
    let address = operand_address(state, operand, byte_length, Access::Write)?;
    memory
        .copy(address, byte_length as usize)
        .map_err(|error| match error {
            X87Error::MemoryFault(mut info) => {
                info.access = Access::Write;
                CpuError::Memory(info)
            }
            other => memory_to_cpu(other),
        })?;
    Ok(address)
}

/// `#stackOperand(offset)`: 32-bit-wrapped SS-relative memory operand.
fn stack_operand(offset: u64) -> X86OperandKind {
    X86OperandKind::Memory {
        offset: offset & 0xffff_ffff,
        segment: Segment::Ss,
        stack_pointer_base: true,
    }
}

/// `#push(d, width, value)`.
fn push(
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    width: u32,
    value: u64,
) -> Result<(), CpuError> {
    let pointer = reg_read(state, 4, 32, false)?.wrapping_sub((width / 8) as u64) & 0xffff_ffff;
    write_operand(state, memory, &stack_operand(pointer), width, value)?;
    reg_write(state, 4, 32, pointer, false)
}

/// `#pop(d, width)`.
fn pop(
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    width: u32,
) -> Result<u64, CpuError> {
    let pointer = reg_read(state, 4, 32, false)?;
    let value = read_operand(state, memory, &stack_operand(pointer), width)?;
    reg_write(
        state,
        4,
        32,
        (pointer + (width / 8) as u64) & 0xffff_ffff,
        false,
    )?;
    Ok(value)
}

/// `#lock(d, operand, allowed)`.
fn check_lock(
    prefixes: &Prefixes,
    operand: &X86OperandKind,
    allowed: bool,
) -> Result<(), CpuError> {
    if prefixes.lock && (!allowed || matches!(operand, X86OperandKind::Register { .. })) {
        return Err(CpuError::processor(
            6,
            "LOCK requires a supported read-modify-write memory destination",
        ));
    }
    Ok(())
}

/// `#alu(d, operation, width, destination, right)`: lock, read, check, alu,
/// write. The caller evaluates the right operand first (TS argument order).
fn alu_op(
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    prefixes: &Prefixes,
    operation: AluOperation,
    width: u32,
    destination: &X86OperandKind,
    right: u64,
) -> Result<(), CpuError> {
    let write = operation != AluOperation::Cmp && operation != AluOperation::Test;
    check_lock(prefixes, destination, write)?;
    let left = read_operand(state, memory, destination, width)?;
    if write {
        check_write(state, memory, destination, width)?;
    }
    let value = bridge_alu(state, operation, width, left, right);
    if write {
        write_operand(state, memory, destination, width, value)?;
    }
    Ok(())
}

/// `#incdec(d, operand, width, decrement)`: ALU op preserving carry.
fn incdec(
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    prefixes: &Prefixes,
    operand: &X86OperandKind,
    width: u32,
    decrement: bool,
) -> Result<(), CpuError> {
    let carry = state.flags.get(GuestFlag::Carry);
    alu_op(
        state,
        memory,
        prefixes,
        if decrement {
            AluOperation::Sub
        } else {
            AluOperation::Add
        },
        width,
        operand,
        1,
    )?;
    state.flags.set(GuestFlag::Carry, carry);
    Ok(())
}

/// `#setSelector(segment, selector)`: CS cannot be loaded; a changed
/// selector needs descriptor resolution the driver cannot provide.
fn set_selector(state: &ProcessorState, index: u8, selector: u64) -> Result<(), CpuError> {
    let (seg, name) = segment_of_index(state, index)?;
    if index == 1 {
        return Err(CpuError::processor(6, "MOV cannot load CS"));
    }
    let selector16 = selector & 0xffff;
    if selector16 != seg.selector as u64 {
        return Err(CpuError::Unsupported(format!(
            "Segment descriptor resolution for {name}=0x{selector16:x} is unavailable"
        )));
    }
    Ok(())
}

/// `#popSegment(d, segment)`.
fn pop_segment(
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    width: u32,
    index: u8,
) -> Result<(), CpuError> {
    let value = pop(state, memory, width)? & 0xffff;
    set_selector(state, index, value)
}

/// `#enter(d)`.
fn enter(
    decoder: &mut X86Decoder<'_>,
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    prefixes: &Prefixes,
) -> Result<(), CpuError> {
    let allocation = decode!(decoder, state, decoder.immediate(16));
    let nesting = (decode!(decoder, state, decoder.byte()) & 31) as u32;
    let width = prefixes.operand_bits;
    let prior_frame = reg_read(state, 5, width as u8, false)?;
    let mut values: Vec<u64> = vec![prior_frame];
    let frame = reg_read(state, 4, 32, false)?.wrapping_sub((width / 8) as u64) & 0xffff_ffff;
    for level in 1..nesting {
        let offset = (prior_frame as i128 - (level as i128) * (width / 8) as i128) as u64;
        values.push(read_operand(state, memory, &stack_operand(offset), width)?);
    }
    if nesting != 0 {
        values.push(frame);
    }
    let final_stack = reg_read(state, 4, 32, false)?
        .wrapping_sub((values.len() as u64) * (width / 8) as u64)
        & 0xffff_ffff;
    let operand = stack_operand(final_stack);
    check_write_range(
        state,
        memory,
        &operand,
        (values.len() as u64) * (width / 8) as u64,
    )?;
    for value in values {
        push(state, memory, width, value)?;
    }
    reg_write(state, 5, width as u8, frame, false)?;
    reg_write(
        state,
        4,
        32,
        final_stack.wrapping_sub(allocation) & 0xffff_ffff,
        false,
    )?;
    Ok(())
}

/// `#string(d)`: one pass (REP restarts via the decoder cursor).
fn string_op(
    decoder: &mut X86Decoder<'_>,
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    prefixes: &Prefixes,
    op: u8,
) -> Result<(), CpuError> {
    let width = if op & 1 == 0 {
        8
    } else {
        prefixes.operand_bits
    };
    let repeated = prefixes.repeat != Repeat::None;
    let address_bits = prefixes.address_bits;
    let count = reg_read(state, 1, address_bits as u8, false)?;
    if repeated && count == 0 {
        return Ok(());
    }
    let source_offset = reg_read(state, 6, address_bits as u8, false)?;
    let destination_offset = reg_read(state, 7, address_bits as u8, false)?;
    let source = X86OperandKind::Memory {
        offset: source_offset,
        segment: prefixes.segment.unwrap_or(Segment::Ds),
        stack_pointer_base: false,
    };
    let destination = X86OperandKind::Memory {
        offset: destination_offset,
        segment: Segment::Es,
        stack_pointer_base: false,
    };
    let increment = (width / 8) as i128
        * if state.flags.get(GuestFlag::Direction) {
            -1
        } else {
            1
        };
    let category = op & 0xfe;
    match category {
        0xa4 => {
            let value = read_operand(state, memory, &source, width)?;
            write_operand(state, memory, &destination, width, value)?;
        }
        0xa6 => {
            let left = read_operand(state, memory, &source, width)?;
            let right = read_operand(state, memory, &destination, width)?;
            bridge_alu(state, AluOperation::Cmp, width, left, right);
        }
        0xaa => {
            let value = reg_read(state, 0, width as u8, false)?;
            write_operand(state, memory, &destination, width, value)?;
        }
        0xac => {
            let value = read_operand(state, memory, &source, width)?;
            reg_write(state, 0, width as u8, value, false)?;
        }
        _ => {
            let value = reg_read(state, 0, width as u8, false)?;
            let right = read_operand(state, memory, &destination, width)?;
            bridge_alu(state, AluOperation::Cmp, width, value, right);
        }
    }
    if category == 0xa4 || category == 0xa6 || category == 0xac {
        reg_write(
            state,
            6,
            address_bits as u8,
            (source_offset as i128 + increment) as u64,
            false,
        )?;
    }
    if category != 0xac {
        reg_write(
            state,
            7,
            address_bits as u8,
            (destination_offset as i128 + increment) as u64,
            false,
        )?;
    }
    if repeated {
        reg_write(state, 1, address_bits as u8, count.wrapping_sub(1), false)?;
        let compare = category == 0xa6 || category == 0xae;
        let zero = state.flags.get(GuestFlag::Zero);
        if count != 1 && (!compare || zero == (prefixes.repeat == Repeat::F3)) {
            decoder.set_cursor(decoder.start());
        }
    }
    Ok(())
}

/// `#unary(d, width)`: F6/F7 group (test/not/neg/mul/imul/div/idiv).
fn unary(
    decoder: &mut X86Decoder<'_>,
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    prefixes: &Prefixes,
    width: u32,
) -> Result<(), CpuError> {
    let decoded = decode!(
        decoder,
        state,
        decoder.modrm(width, &|i, w| register_value(state, i, w))
    );
    check_lock(
        prefixes,
        &decoded.operand,
        decoded.group == 2 || decoded.group == 3,
    )?;
    let operand = read_operand(state, memory, &decoded.operand, width)?;
    match decoded.group {
        0 | 1 => {
            let immediate = decode!(decoder, state, decoder.immediate(width));
            alu_op(
                state,
                memory,
                prefixes,
                AluOperation::Test,
                width,
                &decoded.operand,
                immediate,
            )
        }
        2 => write_operand(state, memory, &decoded.operand, width, !operand),
        3 => {
            check_write(state, memory, &decoded.operand, width)?;
            let value = bridge_alu(state, AluOperation::Sub, width, 0, operand);
            write_operand(state, memory, &decoded.operand, width, value)
        }
        4 | 5 => {
            let signed = decoded.group == 5;
            let low = reg_read(state, 0, width as u8, false)?;
            let product: i128 = if signed {
                sign_extend(width, low) as i64 as i128 * sign_extend(width, operand) as i64 as i128
            } else {
                low as i128 * operand as i128
            };
            let overflow = if signed {
                sign_extend(width, product as u64) as i64 as i128 != product
            } else {
                (product >> width) != 0
            };
            state.flags.set(GuestFlag::Carry, overflow);
            state.flags.set(GuestFlag::Overflow, overflow);
            if width == 8 {
                reg_write(state, 0, 16, product as u64, false)?;
            } else {
                reg_write(state, 0, width as u8, product as u64, false)?;
                reg_write(state, 2, width as u8, (product >> width) as u64, false)?;
            }
            Ok(())
        }
        _ => {
            let low = reg_read(state, 0, width as u8, false)?;
            let raw_dividend = if width == 8 {
                reg_read(state, 0, 16, false)?
            } else {
                (reg_read(state, 2, width as u8, false)? << width) | low
            };
            let signed = decoded.group == 7;
            let divisor: i128 = if signed {
                sign_extend(width, operand) as i64 as i128
            } else {
                operand as i128
            };
            if divisor == 0 {
                return Err(CpuError::processor(0, "Integer division by zero"));
            }
            let dividend: i128 = if signed {
                sign_extend(width * 2, raw_dividend) as i64 as i128
            } else {
                raw_dividend as i128
            };
            let quotient = dividend / divisor;
            let remainder = dividend % divisor;
            let fits = if signed {
                sign_extend(width, quotient as u64) as i64 as i128 == quotient
            } else {
                (quotient as u64) >> width == 0
            };
            if !fits {
                return Err(CpuError::processor(0, "Integer division quotient overflow"));
            }
            reg_write(state, 0, width as u8, quotient as u64, false)?;
            reg_write(
                state,
                if width == 8 { 0 } else { 2 },
                width as u8,
                remainder as u64,
                width == 8,
            )?;
            Ok(())
        }
    }
}

/// `#extended(d)`: two-byte opcode handler (0F prefix).
fn extended(
    decoder: &mut X86Decoder<'_>,
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    numeric: &dyn NumericTransport,
    prefixes: &Prefixes,
) -> Result<(), CpuError> {
    let op = decode!(decoder, state, decoder.byte());
    let width = prefixes.operand_bits;
    if prefixes.lock && ![0xabu8, 0xb0, 0xb1, 0xb3, 0xba, 0xbb, 0xc0, 0xc1, 0xc7].contains(&op) {
        return Err(CpuError::processor(6, "LOCK is invalid for this 0F opcode"));
    }
    if (0x80..=0x8f).contains(&op) {
        let relative = decode!(decoder, state, decoder.signed(width));
        if bridge_condition(state, op & 15)? {
            decoder.set_cursor(mask(
                width,
                (decoder.cursor() as i128 + relative as i128) as u64,
            ));
        }
        return Ok(());
    }
    if (0x90..=0x9f).contains(&op) {
        let decoded = decode!(
            decoder,
            state,
            decoder.modrm(8, &|i, w| register_value(state, i, w))
        );
        let value = if bridge_condition(state, op & 15)? {
            1
        } else {
            0
        };
        return write_operand(state, memory, &decoded.operand, 8, value);
    }
    if (0x40..=0x4f).contains(&op) {
        let decoded = decode!(
            decoder,
            state,
            decoder.modrm(width, &|i, w| register_value(state, i, w))
        );
        let value = read_operand(state, memory, &decoded.operand, width)?;
        if bridge_condition(state, op & 15)? {
            return write_operand(state, memory, &kind_of(&decoded.register), width, value);
        }
        return Ok(());
    }
    if (0xc8..=0xcf).contains(&op) {
        if width != 32 {
            return Err(CpuError::Unsupported(
                "16-bit BSWAP has undefined architectural behavior".to_string(),
            ));
        }
        let operand = X86OperandKind::Register {
            index: op & 7,
            high_byte: false,
        };
        let value = read_operand(state, memory, &operand, 32)?;
        let swapped = ((value & 0xff) << 24)
            | ((value & 0xff00) << 8)
            | ((value >> 8) & 0xff00)
            | ((value >> 24) & 0xff);
        return write_operand(state, memory, &operand, 32, swapped);
    }
    match op {
        0x0b => Err(CpuError::processor(6, "UD2 invalid opcode")),
        0xa2 => {
            let result = crate::guest_regs::virtual_cpuid(reg_read(state, 0, 32, false)?, true);
            reg_write(state, 0, 32, result.eax, false)?;
            reg_write(state, 3, 32, result.ebx, false)?;
            reg_write(state, 1, 32, result.ecx, false)?;
            reg_write(state, 2, 32, result.edx, false)?;
            Ok(())
        }
        0x1f => {
            let decoded = decode!(
                decoder,
                state,
                decoder.modrm(width, &|i, w| register_value(state, i, w))
            );
            if decoded.group != 0 {
                return Err(CpuError::processor(6, "Invalid multi-byte NOP selector"));
            }
            Ok(())
        }
        0xa0 => push(state, memory, width, state.segments.fs.selector as u64),
        0xa1 => pop_segment(state, memory, width, 4),
        0xa8 => push(state, memory, width, state.segments.gs.selector as u64),
        0xa9 => pop_segment(state, memory, width, 5),
        0xaf => {
            let decoded = decode!(
                decoder,
                state,
                decoder.modrm(width, &|i, w| register_value(state, i, w))
            );
            let left = read_operand(state, memory, &kind_of(&decoded.register), width)?;
            let right = read_operand(state, memory, &decoded.operand, width)?;
            let value = bridge_imul(state, width, left, right);
            write_operand(state, memory, &kind_of(&decoded.register), width, value)
        }
        0xb6 | 0xb7 | 0xbe | 0xbf => {
            let bits = if op & 1 == 0 { 8 } else { 16 };
            let decoded = decode!(
                decoder,
                state,
                decoder.modrm(bits, &|i, w| register_value(state, i, w))
            );
            let value = read_operand(state, memory, &decoded.operand, bits)?;
            let result = if op >= 0xbe {
                sign_extend(bits, value)
            } else {
                value
            };
            write_operand(
                state,
                memory,
                &X86OperandKind::Register {
                    index: decoded.group,
                    high_byte: false,
                },
                width,
                result,
            )
        }
        0xbc | 0xbd => {
            let decoded = decode!(
                decoder,
                state,
                decoder.modrm(width, &|i, w| register_value(state, i, w))
            );
            let value = read_operand(state, memory, &decoded.operand, width)?;
            state.flags.set(GuestFlag::Zero, value == 0);
            if value != 0 {
                let mut bit: i64 = if op == 0xbc { 0 } else { width as i64 - 1 };
                while (value >> bit) & 1 == 0 {
                    bit += if op == 0xbc { 1 } else { -1 };
                }
                write_operand(
                    state,
                    memory,
                    &kind_of(&decoded.register),
                    width,
                    bit as u64,
                )?;
            }
            Ok(())
        }
        0xb0 | 0xb1 | 0xc0 | 0xc1 => {
            let bits = if op & 1 == 0 { 8 } else { width };
            let decoded = decode!(
                decoder,
                state,
                decoder.modrm(bits, &|i, w| register_value(state, i, w))
            );
            check_lock(prefixes, &decoded.operand, true)?;
            let destination = read_operand(state, memory, &decoded.operand, bits)?;
            let source = read_operand(state, memory, &kind_of(&decoded.register), bits)?;
            check_write(state, memory, &decoded.operand, bits)?;
            if op < 0xc0 {
                let accumulator = reg_read(state, 0, bits as u8, false)?;
                bridge_alu(state, AluOperation::Cmp, bits, accumulator, destination);
                if accumulator == destination {
                    write_operand(state, memory, &decoded.operand, bits, source)?;
                } else {
                    write_operand(state, memory, &decoded.operand, bits, destination)?;
                    reg_write(state, 0, bits as u8, destination, false)?;
                }
            } else {
                let result = bridge_alu(state, AluOperation::Add, bits, destination, source);
                write_operand(
                    state,
                    memory,
                    &kind_of(&decoded.register),
                    bits,
                    destination,
                )?;
                write_operand(state, memory, &decoded.operand, bits, result)?;
            }
            Ok(())
        }
        0xa3 | 0xab | 0xb3 | 0xbb | 0xba => bit_op(decoder, state, memory, prefixes, op),
        0xa4 | 0xa5 | 0xac | 0xad => double_shift(decoder, state, memory, prefixes, op),
        0xc7 => compare_exchange8(decoder, state, memory, prefixes),
        _ => {
            if (0x10..=0x17).contains(&op)
                || (0x28..=0x2f).contains(&op)
                || (0x50..=0x7f).contains(&op)
                || (0xc2..=0xc6).contains(&op)
                || op >= 0xd0
                || op == 0xae
            {
                floating(decoder, state, memory, numeric, prefixes, Some(op))
            } else {
                Err(CpuError::Unsupported(format!(
                    "Unsupported i386 opcode 0f {:02x} at 0x{:x}",
                    op,
                    decoder.start()
                )))
            }
        }
    }
}

/// `#bit(d, op)`: BT/BTS/BTR/BTC (register index or immediate bit).
fn bit_op(
    decoder: &mut X86Decoder<'_>,
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    prefixes: &Prefixes,
    op: u8,
) -> Result<(), CpuError> {
    let width = prefixes.operand_bits;
    let decoded = decode!(
        decoder,
        state,
        decoder.modrm(width, &|i, w| register_value(state, i, w))
    );
    let operation: u8 = if op == 0xba {
        decoded.group
    } else if op == 0xa3 {
        4
    } else if op == 0xab {
        5
    } else if op == 0xb3 {
        6
    } else {
        7
    };
    if operation < 4 {
        return Err(CpuError::processor(
            6,
            "Invalid bit-operation group selector",
        ));
    }
    check_lock(prefixes, &decoded.operand, operation != 4)?;
    let index: i128 = if op == 0xba {
        decode!(decoder, state, decoder.byte()) as i128
    } else {
        let value = read_operand(state, memory, &kind_of(&decoded.register), width)?;
        sign_extend(width, value) as i64 as i128
    };
    let bit = mask(if width == 16 { 4 } else { 5 }, index as u64) as i128;
    let mut operand = decoded.operand;
    if let X86OperandKind::Memory {
        offset,
        segment,
        stack_pointer_base,
    } = decoded.operand
    {
        if op != 0xba {
            let quotient = (index - bit) / (width as i128);
            operand = X86OperandKind::Memory {
                offset: ((offset as i128 + quotient * (width / 8) as i128) as u64)
                    & mask(prefixes.address_bits, u64::MAX),
                segment,
                stack_pointer_base,
            };
        }
    }
    let value = read_operand(state, memory, &operand, width)?;
    let bit_mask = 1u64 << bit;
    if operation != 4 {
        check_write(state, memory, &operand, width)?;
    }
    state.flags.set(GuestFlag::Carry, (value & bit_mask) != 0);
    if operation != 4 {
        let next = if operation == 5 {
            value | bit_mask
        } else if operation == 6 {
            value & !bit_mask
        } else {
            value ^ bit_mask
        };
        write_operand(state, memory, &operand, width, next)?;
    }
    Ok(())
}

/// `#doubleShift(d, op)`: SHLD/SHRD (count from CL or immediate).
fn double_shift(
    decoder: &mut X86Decoder<'_>,
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    prefixes: &Prefixes,
    op: u8,
) -> Result<(), CpuError> {
    let width = prefixes.operand_bits;
    let decoded = decode!(
        decoder,
        state,
        decoder.modrm(width, &|i, w| register_value(state, i, w))
    );
    let count: u32 = if op & 1 == 0 {
        (decode!(decoder, state, decoder.byte()) & 31) as u32
    } else {
        (reg_read(state, 1, 8, false)? & 31) as u32
    };
    if count > width {
        return Err(CpuError::Unsupported(
            "SHLD/SHRD count exceeding operand width has undefined behavior".to_string(),
        ));
    }
    let value = read_operand(state, memory, &decoded.operand, width)?;
    let source = read_operand(state, memory, &kind_of(&decoded.register), width)?;
    if count == 0 {
        return Ok(());
    }
    check_write(state, memory, &decoded.operand, width)?;
    let left = op < 0xac;
    let result = mask(
        width,
        if left {
            (value << count) | (source >> (width - count))
        } else {
            (value >> count) | (source << (width - count))
        },
    );
    let carry = if left {
        (value >> (width - count)) & 1 != 0
    } else {
        (value >> (count - 1)) & 1 != 0
    };
    let old_overflow = state.flags.get(GuestFlag::Overflow);
    let old_auxiliary = state.flags.get(GuestFlag::AuxiliaryCarry);
    bridge_alu(state, AluOperation::Or, width, result, 0);
    state.flags.set(GuestFlag::Carry, carry);
    state.flags.set(GuestFlag::AuxiliaryCarry, old_auxiliary);
    state.flags.set(
        GuestFlag::Overflow,
        if count == 1 {
            ((value ^ result) & (1u64 << (width - 1))) != 0
        } else {
            old_overflow
        },
    );
    write_operand(state, memory, &decoded.operand, width, result)
}

/// `#compareExchange8(d)`: CMPXCHG8B only (memory form).
fn compare_exchange8(
    decoder: &mut X86Decoder<'_>,
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    _prefixes: &Prefixes,
) -> Result<(), CpuError> {
    let decoded = decode!(
        decoder,
        state,
        decoder.modrm(32, &|i, w| register_value(state, i, w))
    );
    if decoded.group != 1 || !matches!(decoded.operand, X86OperandKind::Memory { .. }) {
        return Err(CpuError::Unsupported(
            "Only memory CMPXCHG8B is supported in 0F C7 group".to_string(),
        ));
    }
    let address = operand_address(state, &decoded.operand, 8, Access::Read)?;
    let mut value_bytes = [0u8; 8];
    memory
        .copy_into(address, &mut value_bytes)
        .map_err(memory_to_cpu)?;
    check_write_range(state, memory, &decoded.operand, 8)?;
    let expected = (reg_read(state, 2, 32, false)? << 32) | reg_read(state, 0, 32, false)?;
    let old_value = u64::from_le_bytes(value_bytes);
    let equal = old_value == expected;
    let new_value = if equal {
        (reg_read(state, 1, 32, false)? << 32) | reg_read(state, 3, 32, false)?
    } else {
        old_value
    };
    memory
        .write(address, &new_value.to_le_bytes())
        .map_err(memory_to_cpu)?;
    state.flags.set(GuestFlag::Zero, equal);
    if !equal {
        reg_write(state, 0, 32, old_value, false)?;
        reg_write(state, 2, 32, old_value >> 32, false)?;
    }
    Ok(())
}

/// `#floating(d, secondaryOpcode)`: delegate to the numeric transport.
fn floating(
    decoder: &mut X86Decoder<'_>,
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    numeric: &dyn NumericTransport,
    prefixes: &Prefixes,
    secondary: Option<u8>,
) -> Result<(), CpuError> {
    let decoded = if prefixes.opcode == 0x9b || secondary == Some(0x77) {
        None
    } else {
        Some(decode!(
            decoder,
            state,
            decoder.modrm(prefixes.operand_bits, &|i, w| register_value(state, i, w))
        ))
    };
    let mut operand = None;
    if let Some(ref decoded) = decoded {
        operand = Some(match decoded.operand {
            X86OperandKind::Memory { .. } => {
                NumericOperand::Memory(operand_address(state, &decoded.operand, 1, Access::Read)?)
            }
            X86OperandKind::Register { index, .. } => NumericOperand::Register(index),
        });
    }
    let needs_immediate = matches!(
        secondary,
        Some(code) if [0x70u8, 0x71, 0x72, 0x73, 0xc2, 0xc4, 0xc5, 0xc6].contains(&code)
    );
    let immediate = if needs_immediate {
        Some(decode!(decoder, state, decoder.byte()))
    } else {
        None
    };
    let instruction = NumericInstruction {
        opcode: prefixes.opcode,
        secondary_opcode: secondary,
        modrm: decoded.as_ref().map(|d| d.byte),
        register_index: decoded.as_ref().map(|d| d.group).unwrap_or(0),
        operand,
        prefix: match prefixes.repeat {
            Repeat::F2 => 0xf2,
            Repeat::F3 => 0xf3,
            Repeat::None => {
                if prefixes.operand_bits == 16 {
                    0x66
                } else {
                    0
                }
            }
        },
        operand_bits: prefixes.operand_bits as u8,
        immediate,
    };
    match numeric
        .execute_numeric(state, memory, &instruction)
        .map_err(numeric_to_cpu)?
    {
        NumericOutcome::Executed => Ok(()),
        NumericOutcome::Unsupported(detail) => Err(CpuError::Unsupported(detail.to_string())),
        NumericOutcome::Exception { vector, detail } => Err(CpuError::Processor {
            vector,
            error_code: None,
            detail: detail.to_string(),
        }),
    }
}

/// Convert a numeric-transport engine error onto a CPU error.
fn numeric_to_cpu(error: X87Error) -> CpuError {
    match error {
        X87Error::MemoryFault(info) => CpuError::Memory(info),
        X87Error::DeferredException | X87Error::PendingException => CpuError::Processor {
            vector: 16,
            error_code: None,
            detail: "Pending x87 floating-point exception".to_string(),
        },
        other => CpuError::Unsupported(other.to_string()),
    }
}

/// `#execute(d)`: decode prefixes then dispatch on the opcode. Returns
/// whether the instruction halts (HLT).
fn execute_one(
    decoder: &mut X86Decoder<'_>,
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    numeric: &dyn NumericTransport,
) -> Result<bool, CpuError> {
    let prefixes = decode!(decoder, state, decoder.prefixes());
    let op = prefixes.opcode;
    let width = prefixes.operand_bits;
    let register = |index: u8, bits: u32| X86OperandKind::Register {
        index,
        high_byte: bits == 8 && index >= 4,
    };
    if prefixes.lock
        && !(op <= 0x3b && (op & 7) <= 3)
        && ![
            0x80u8, 0x81, 0x82, 0x83, 0x86, 0x87, 0xf6, 0xf7, 0xfe, 0xff, 0x0f,
        ]
        .contains(&op)
    {
        return Err(CpuError::processor(
            6,
            format!("LOCK is invalid for opcode 0x{op:x}"),
        ));
    }
    if op <= 0x3d && (op & 7) <= 5 {
        let operation = arithmetic_operation(op >> 3);
        let form = op & 7;
        let bits = if form & 1 == 0 { 8 } else { width };
        if form <= 3 {
            let decoded = decode!(
                decoder,
                state,
                decoder.modrm(bits, &|i, w| register_value(state, i, w))
            );
            if form < 2 {
                let right = read_operand(state, memory, &kind_of(&decoded.register), bits)?;
                alu_op(
                    state,
                    memory,
                    &prefixes,
                    operation,
                    bits,
                    &decoded.operand,
                    right,
                )?;
            } else {
                let right = read_operand(state, memory, &decoded.operand, bits)?;
                alu_op(
                    state,
                    memory,
                    &prefixes,
                    operation,
                    bits,
                    &kind_of(&decoded.register),
                    right,
                )?;
            }
        } else {
            let right = decode!(decoder, state, decoder.immediate(bits));
            alu_op(
                state,
                memory,
                &prefixes,
                operation,
                bits,
                &register(0, bits),
                right,
            )?;
        }
        return Ok(false);
    }
    if (0x40..=0x4f).contains(&op) {
        incdec(
            state,
            memory,
            &prefixes,
            &register(op & 7, width),
            width,
            op >= 0x48,
        )?;
        return Ok(false);
    }
    if (0x50..=0x57).contains(&op) {
        let value = read_operand(state, memory, &register(op & 7, width), width)?;
        push(state, memory, width, value)?;
        return Ok(false);
    }
    if (0x58..=0x5f).contains(&op) {
        let value = pop(state, memory, width)?;
        write_operand(state, memory, &register(op & 7, width), width, value)?;
        return Ok(false);
    }
    if (0x70..=0x7f).contains(&op) {
        let relative = decode!(decoder, state, decoder.signed(8));
        if bridge_condition(state, op & 15)? {
            decoder.set_cursor(mask(
                width,
                (decoder.cursor() as i128 + relative as i128) as u64,
            ));
        }
        return Ok(false);
    }
    if (0x91..=0x97).contains(&op) {
        let operand = register(op & 7, width);
        let accumulator = register(0, width);
        let left = read_operand(state, memory, &accumulator, width)?;
        let right = read_operand(state, memory, &operand, width)?;
        write_operand(state, memory, &accumulator, width, right)?;
        write_operand(state, memory, &operand, width, left)?;
        return Ok(false);
    }
    if (0xb0..=0xbf).contains(&op) {
        let bits = if op < 0xb8 { 8 } else { width };
        let value = decode!(decoder, state, decoder.immediate(bits));
        write_operand(state, memory, &register(op & 7, bits), bits, value)?;
        return Ok(false);
    }
    if (0xd8..=0xdf).contains(&op) {
        floating(decoder, state, memory, numeric, &prefixes, None)?;
        return Ok(false);
    }
    match op {
        0x0f => {
            extended(decoder, state, memory, numeric, &prefixes)?;
            Ok(false)
        }
        0x06 => {
            push(state, memory, width, state.segments.es.selector as u64)?;
            Ok(false)
        }
        0x0e => {
            push(state, memory, width, state.segments.cs.selector as u64)?;
            Ok(false)
        }
        0x16 => {
            push(state, memory, width, state.segments.ss.selector as u64)?;
            Ok(false)
        }
        0x1e => {
            push(state, memory, width, state.segments.ds.selector as u64)?;
            Ok(false)
        }
        0x07 => {
            pop_segment(state, memory, width, 0)?;
            Ok(false)
        }
        0x17 => {
            pop_segment(state, memory, width, 2)?;
            Ok(false)
        }
        0x1f => {
            pop_segment(state, memory, width, 3)?;
            Ok(false)
        }
        0x60 => {
            let initial_sp = reg_read(state, 4, width as u8, false)?;
            let stack = reg_read(state, 4, 32, false)?;
            let target = stack_operand(stack.wrapping_sub((width / 8) as u64));
            // TS: `memory.check(d.address(target, width, "write"), width, "write")`.
            check_write_range(state, memory, &target, width as u64)?;
            for index in 0..8u8 {
                let value = if index == 4 {
                    initial_sp
                } else {
                    read_operand(state, memory, &register(index, width), width)?
                };
                push(state, memory, width, value)?;
            }
            Ok(false)
        }
        0x61 => {
            for index in (0..8u8).rev() {
                let value = pop(state, memory, width)?;
                if index != 4 {
                    write_operand(state, memory, &register(index, width), width, value)?;
                }
            }
            Ok(false)
        }
        0x68 => {
            let value = decode!(decoder, state, decoder.immediate(width));
            push(state, memory, width, value)?;
            Ok(false)
        }
        0x6a => {
            let value = decode!(decoder, state, decoder.signed(8));
            push(state, memory, width, value as u64)?;
            Ok(false)
        }
        0x69 | 0x6b => {
            let decoded = decode!(
                decoder,
                state,
                decoder.modrm(width, &|i, w| register_value(state, i, w))
            );
            let immediate = if op == 0x6b {
                decode!(decoder, state, decoder.signed(8)) as u64
            } else {
                decode!(decoder, state, decoder.signed(width)) as u64
            };
            let left = read_operand(state, memory, &decoded.operand, width)?;
            let value = bridge_imul(state, width, left, immediate);
            write_operand(state, memory, &kind_of(&decoded.register), width, value)?;
            Ok(false)
        }
        0x80..=0x83 => {
            let bits = if op == 0x80 || op == 0x82 { 8 } else { width };
            let decoded = decode!(
                decoder,
                state,
                decoder.modrm(bits, &|i, w| register_value(state, i, w))
            );
            let operation = arithmetic_operation(decoded.group);
            let right = if op == 0x83 {
                decode!(decoder, state, decoder.signed(8)) as u64
            } else {
                decode!(decoder, state, decoder.immediate(bits))
            };
            alu_op(
                state,
                memory,
                &prefixes,
                operation,
                bits,
                &decoded.operand,
                right,
            )?;
            Ok(false)
        }
        0x84 | 0x85 => {
            let bits = if op == 0x84 { 8 } else { width };
            let decoded = decode!(
                decoder,
                state,
                decoder.modrm(bits, &|i, w| register_value(state, i, w))
            );
            let right = read_operand(state, memory, &kind_of(&decoded.register), bits)?;
            alu_op(
                state,
                memory,
                &prefixes,
                AluOperation::Test,
                bits,
                &decoded.operand,
                right,
            )?;
            Ok(false)
        }
        0x86 | 0x87 => {
            let bits = if op == 0x86 { 8 } else { width };
            let decoded = decode!(
                decoder,
                state,
                decoder.modrm(bits, &|i, w| register_value(state, i, w))
            );
            let old = read_operand(state, memory, &decoded.operand, bits)?;
            let replacement = read_operand(state, memory, &kind_of(&decoded.register), bits)?;
            check_lock(&prefixes, &decoded.operand, true)?;
            write_operand(state, memory, &decoded.operand, bits, replacement)?;
            write_operand(state, memory, &kind_of(&decoded.register), bits, old)?;
            Ok(false)
        }
        0x88..=0x8b => {
            let bits = if op & 1 == 0 { 8 } else { width };
            let decoded = decode!(
                decoder,
                state,
                decoder.modrm(bits, &|i, w| register_value(state, i, w))
            );
            if op < 0x8a {
                let value = read_operand(state, memory, &kind_of(&decoded.register), bits)?;
                write_operand(state, memory, &decoded.operand, bits, value)?;
            } else {
                let value = read_operand(state, memory, &decoded.operand, bits)?;
                write_operand(state, memory, &kind_of(&decoded.register), bits, value)?;
            }
            Ok(false)
        }
        0x8c | 0x8e => {
            let decoded = decode!(
                decoder,
                state,
                decoder.modrm(16, &|i, w| register_value(state, i, w))
            );
            if op == 0x8c {
                let (seg, _) = segment_of_index(state, decoded.group)?;
                let write_width = if matches!(decoded.operand, X86OperandKind::Register { .. }) {
                    width
                } else {
                    16
                };
                write_operand(
                    state,
                    memory,
                    &decoded.operand,
                    write_width,
                    seg.selector as u64,
                )?;
            } else {
                let value = read_operand(state, memory, &decoded.operand, 16)?;
                set_selector(state, decoded.group, value)?;
            }
            Ok(false)
        }
        0x8d => {
            let decoded = decode!(
                decoder,
                state,
                decoder.modrm(width, &|i, w| register_value(state, i, w))
            );
            let X86OperandKind::Memory { offset, .. } = decoded.operand else {
                return Err(CpuError::processor(
                    6,
                    "LEA requires a memory addressing form",
                ));
            };
            write_operand(state, memory, &kind_of(&decoded.register), width, offset)?;
            Ok(false)
        }
        0x8f => {
            let decoded = decode!(
                decoder,
                state,
                decoder.modrm(width, &|i, w| register_value(state, i, w))
            );
            if decoded.group != 0 {
                return Err(CpuError::processor(6, "Invalid POP group selector"));
            }
            let value = pop(state, memory, width)?;
            let target = match decoded.operand {
                X86OperandKind::Memory {
                    offset,
                    segment,
                    stack_pointer_base,
                } if stack_pointer_base => X86OperandKind::Memory {
                    offset: (offset + (width / 8) as u64) & mask(prefixes.address_bits, u64::MAX),
                    segment,
                    stack_pointer_base,
                },
                other => other,
            };
            write_operand(state, memory, &target, width, value)?;
            Ok(false)
        }
        0x90 => Ok(false),
        0x98 => {
            let value = reg_read(state, 0, width as u8, false)?;
            reg_write(
                state,
                0,
                width as u8,
                sign_extend(if width == 16 { 8 } else { 16 }, value),
                false,
            )?;
            Ok(false)
        }
        0x99 => {
            let value = reg_read(state, 0, width as u8, false)?;
            let negative = (sign_extend(width, value) as i64 as i128) < 0;
            reg_write(
                state,
                2,
                width as u8,
                if negative { u64::MAX } else { 0 },
                false,
            )?;
            Ok(false)
        }
        0x9b => {
            floating(decoder, state, memory, numeric, &prefixes, None)?;
            Ok(false)
        }
        0x9c => {
            push(state, memory, width, (state.flags.value() & !0x30000) | 2)?;
            Ok(false)
        }
        0x9d => {
            let value = pop(state, memory, width)?;
            let bit_mask = if width == 16 { 0x4dd5 } else { 0x244dd5 };
            state
                .flags
                .set_value(((state.flags.value() & !bit_mask) | (value & bit_mask) | 2) & !0x10000);
            Ok(false)
        }
        0x9e => {
            let value = reg_read(state, 0, 8, true)?;
            state
                .flags
                .set_value((state.flags.value() & !0xd5) | (value & 0xd5));
            Ok(false)
        }
        0x9f => {
            reg_write(state, 0, 8, (state.flags.value() & 0xd5) | 2, true)?;
            Ok(false)
        }
        0xa0..=0xa3 => {
            let bits = if op & 1 == 0 { 8 } else { width };
            let offset = decode!(decoder, state, decoder.immediate(prefixes.address_bits));
            let operand = X86OperandKind::Memory {
                offset,
                segment: prefixes.segment.unwrap_or(Segment::Ds),
                stack_pointer_base: false,
            };
            if op < 0xa2 {
                let value = read_operand(state, memory, &operand, bits)?;
                write_operand(
                    state,
                    memory,
                    &X86OperandKind::Register {
                        index: 0,
                        high_byte: false,
                    },
                    bits,
                    value,
                )?;
            } else {
                let value = read_operand(
                    state,
                    memory,
                    &X86OperandKind::Register {
                        index: 0,
                        high_byte: false,
                    },
                    bits,
                )?;
                write_operand(state, memory, &operand, bits, value)?;
            }
            Ok(false)
        }
        0xa4 | 0xa5 | 0xa6 | 0xa7 | 0xaa | 0xab | 0xac | 0xad | 0xae | 0xaf => {
            string_op(decoder, state, memory, &prefixes, op)?;
            Ok(false)
        }
        0xa8 | 0xa9 => {
            let bits = if op == 0xa8 { 8 } else { width };
            let right = decode!(decoder, state, decoder.immediate(bits));
            alu_op(
                state,
                memory,
                &prefixes,
                AluOperation::Test,
                bits,
                &X86OperandKind::Register {
                    index: 0,
                    high_byte: false,
                },
                right,
            )?;
            Ok(false)
        }
        0xc0 | 0xc1 | 0xd0..=0xd3 => {
            let bits = if op & 1 == 0 { 8 } else { width };
            let decoded = decode!(
                decoder,
                state,
                decoder.modrm(bits, &|i, w| register_value(state, i, w))
            );
            let count: u32 = if op < 0xd0 {
                decode!(decoder, state, decoder.byte()) as u32
            } else if op < 0xd2 {
                1
            } else {
                reg_read(state, 1, 8, false)? as u32
            };
            let value = read_operand(state, memory, &decoded.operand, bits)?;
            check_write(state, memory, &decoded.operand, bits)?;
            let result = bridge_shift(state, shift_operation(decoded.group), bits, value, count);
            write_operand(state, memory, &decoded.operand, bits, result)?;
            Ok(false)
        }
        0xc2 | 0xc3 => {
            let adjustment = if op == 0xc2 {
                decode!(decoder, state, decoder.immediate(16))
            } else {
                0
            };
            let target = pop(state, memory, width)?;
            decoder.set_cursor(mask(width, target));
            let new_sp = (reg_read(state, 4, 32, false)? + adjustment) & 0xffff_ffff;
            reg_write(state, 4, 32, new_sp, false)?;
            Ok(false)
        }
        0xc6 | 0xc7 => {
            let bits = if op == 0xc6 { 8 } else { width };
            let decoded = decode!(
                decoder,
                state,
                decoder.modrm(bits, &|i, w| register_value(state, i, w))
            );
            if decoded.group != 0 {
                return Err(CpuError::processor(
                    6,
                    "Invalid MOV immediate group selector",
                ));
            }
            let value = decode!(decoder, state, decoder.immediate(bits));
            write_operand(state, memory, &decoded.operand, bits, value)?;
            Ok(false)
        }
        0xc8 => {
            enter(decoder, state, memory, &prefixes)?;
            Ok(false)
        }
        0xc9 => {
            let frame = reg_read(state, 5, 32, false)?;
            reg_write(state, 4, 32, frame, false)?;
            let target = pop(state, memory, width)?;
            reg_write(state, 5, width as u8, target, false)?;
            Ok(false)
        }
        0xcc => Err(CpuError::processor(3, "INT3 breakpoint")),
        0xcd => {
            let byte = decode!(decoder, state, decoder.byte());
            Err(CpuError::processor_with_code(
                13,
                0,
                format!("INT {byte} requires a guest interrupt service"),
            ))
        }
        0xce => {
            if state.flags.get(GuestFlag::Overflow) {
                Err(CpuError::processor(4, "INTO overflow trap"))
            } else {
                Ok(false)
            }
        }
        0xd4 => {
            let base = decode!(decoder, state, decoder.byte()) as u64;
            if base == 0 {
                return Err(CpuError::processor(0, "AAM divide by zero"));
            }
            let value = reg_read(state, 0, 8, false)?;
            reg_write(state, 0, 16, ((value / base) << 8) | (value % base), false)?;
            bridge_result_flags(state, 8, value % base);
            Ok(false)
        }
        0xd5 => {
            let base = decode!(decoder, state, decoder.byte()) as u64;
            let result = mask(
                8,
                reg_read(state, 0, 8, false)? + reg_read(state, 0, 8, true)? * base,
            );
            reg_write(state, 0, 16, result, false)?;
            bridge_result_flags(state, 8, result);
            Ok(false)
        }
        0xd7 => {
            let offset = mask(
                prefixes.address_bits,
                reg_read(state, 3, prefixes.address_bits as u8, false)?
                    + reg_read(state, 0, 8, false)?,
            );
            let operand = X86OperandKind::Memory {
                offset,
                segment: prefixes.segment.unwrap_or(Segment::Ds),
                stack_pointer_base: false,
            };
            let value = read_operand(state, memory, &operand, 8)?;
            reg_write(state, 0, 8, value, false)?;
            Ok(false)
        }
        0xe0..=0xe3 => {
            let displacement = decode!(decoder, state, decoder.signed(8));
            let mut count = reg_read(state, 1, prefixes.address_bits as u8, false)?;
            if op != 0xe3 {
                count = mask(prefixes.address_bits, count.wrapping_sub(1));
                reg_write(state, 1, prefixes.address_bits as u8, count, false)?;
            }
            let zero = state.flags.get(GuestFlag::Zero);
            let take = if op == 0xe3 {
                count == 0
            } else {
                count != 0 && (op == 0xe2 || zero == (op == 0xe1))
            };
            if take {
                decoder.set_cursor(mask(
                    width,
                    (decoder.cursor() as i128 + displacement as i128) as u64,
                ));
            }
            Ok(false)
        }
        0xe8 => {
            let displacement = decode!(decoder, state, decoder.signed(width));
            let next = decoder.cursor();
            push(state, memory, width, next)?;
            decoder.set_cursor(mask(width, (next as i128 + displacement as i128) as u64));
            Ok(false)
        }
        0xe9 | 0xeb => {
            let displacement = decode!(
                decoder,
                state,
                decoder.signed(if op == 0xeb { 8 } else { width })
            );
            decoder.set_cursor(mask(
                width,
                (decoder.cursor() as i128 + displacement as i128) as u64,
            ));
            Ok(false)
        }
        0xf4 => Ok(true),
        0xf5 => {
            let carry = state.flags.get(GuestFlag::Carry);
            state.flags.set(GuestFlag::Carry, !carry);
            Ok(false)
        }
        0xf6 | 0xf7 => {
            unary(
                decoder,
                state,
                memory,
                &prefixes,
                if op == 0xf6 { 8 } else { width },
            )?;
            Ok(false)
        }
        0xf8 => {
            state.flags.set(GuestFlag::Carry, false);
            Ok(false)
        }
        0xf9 => {
            state.flags.set(GuestFlag::Carry, true);
            Ok(false)
        }
        0xfa | 0xfb => Err(CpuError::processor_with_code(
            13,
            0,
            "CLI/STI requires privileged guest execution",
        )),
        0xfc => {
            state.flags.set(GuestFlag::Direction, false);
            Ok(false)
        }
        0xfd => {
            state.flags.set(GuestFlag::Direction, true);
            Ok(false)
        }
        0xfe | 0xff => {
            let bits = if op == 0xfe { 8 } else { width };
            let decoded = decode!(
                decoder,
                state,
                decoder.modrm(bits, &|i, w| register_value(state, i, w))
            );
            if decoded.group <= 1 {
                incdec(
                    state,
                    memory,
                    &prefixes,
                    &decoded.operand,
                    bits,
                    decoded.group == 1,
                )?;
                return Ok(false);
            }
            check_lock(&prefixes, &decoded.operand, false)?;
            if op == 0xfe {
                return Err(CpuError::processor(6, "Invalid FE group selector"));
            }
            let target = read_operand(state, memory, &decoded.operand, width)?;
            match decoded.group {
                2 => {
                    push(state, memory, width, decoder.cursor())?;
                    decoder.set_cursor(target);
                }
                4 => decoder.set_cursor(target),
                6 => push(state, memory, width, target)?,
                group => {
                    return Err(CpuError::Unsupported(format!(
                        "FF group /{group} far transfer is unsupported"
                    )))
                }
            }
            Ok(false)
        }
        _ => Err(CpuError::Unsupported(format!(
            "Unsupported i386 opcode 0x{:02x} at 0x{:x}",
            op,
            decoder.start()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guest_regs::{create_guest_processor_state, Architecture, ProcessorInitialState};
    use crate::x87::{Access, MemoryFaultInfo, X87Error, X87Memory};
    use std::cell::RefCell;

    include!("x86_cpu_goldens.rs");

    const MEM_BASE: u64 = 0x400000;

    /// The oracle's managed 4 KiB read-write-execute region at `MEM_BASE`:
    /// reads/writes outside it fault `unmapped` (null → not a mapped address).
    struct RegionMemory {
        data: Vec<u8>,
    }

    impl RegionMemory {
        fn new(code: &[u8]) -> Self {
            let mut data = vec![0u8; 4096];
            data[..code.len()].copy_from_slice(code);
            Self { data }
        }

        fn fault(access: Access, address: u64, byte_length: u64, reason: &'static str) -> X87Error {
            X87Error::MemoryFault(MemoryFaultInfo {
                access,
                address,
                byte_length,
                reason,
            })
        }

        fn offset(access: Access, address: u64, length: usize) -> Result<usize, X87Error> {
            if address == 0 {
                return Err(Self::fault(
                    access,
                    0,
                    length as u64,
                    "null is not a mapped address",
                ));
            }
            let Some(start) = address.checked_sub(MEM_BASE) else {
                return Err(Self::fault(
                    access,
                    address,
                    length as u64,
                    "range includes unmapped bytes",
                ));
            };
            if start
                .checked_add(length as u64)
                .is_none_or(|end| end > 4096)
            {
                return Err(Self::fault(
                    access,
                    address,
                    length as u64,
                    "range includes unmapped bytes",
                ));
            }
            Ok(start as usize)
        }
    }

    impl X87Memory for RegionMemory {
        fn copy(&self, address: u64, byte_length: usize) -> Result<Vec<u8>, X87Error> {
            let start = Self::offset(Access::Read, address, byte_length)?;
            Ok(self.data[start..start + byte_length].to_vec())
        }

        fn copy_into(&self, address: u64, destination: &mut [u8]) -> Result<(), X87Error> {
            let start = Self::offset(Access::Read, address, destination.len())?;
            destination.copy_from_slice(&self.data[start..start + destination.len()]);
            Ok(())
        }

        fn write(&mut self, address: u64, bytes: &[u8]) -> Result<(), X87Error> {
            let start = Self::offset(Access::Write, address, bytes.len())?;
            self.data[start..start + bytes.len()].copy_from_slice(bytes);
            Ok(())
        }

        fn is_managed(&self) -> bool {
            true
        }
    }

    /// Records numeric invocations and executes them trivially (the oracle's
    /// numeric stub returns `executed` without touching state).
    type NumericLog = (u8, u8, Option<u8>, Option<u64>);
    struct RecordingNumeric {
        log: RefCell<Vec<NumericLog>>,
    }

    impl NumericTransport for RecordingNumeric {
        fn execute_numeric(
            &self,
            _state: &mut ProcessorState,
            _memory: &mut dyn X87Memory,
            instruction: &NumericInstruction,
        ) -> Result<NumericOutcome, X87Error> {
            let operand = match instruction.operand {
                Some(NumericOperand::Register(index)) => Some(index as u64),
                Some(NumericOperand::Memory(address)) => Some(address),
                None => None,
            };
            self.log.borrow_mut().push((
                instruction.opcode,
                instruction.register_index,
                instruction.secondary_opcode,
                operand,
            ));
            Ok(NumericOutcome::Executed)
        }
    }

    fn run_case(case: &CpuCase, case_index: usize, fast: bool, expected: &CpuExpected) {
        let mode = if fast { "fast" } else { "generic" };
        let desc = format!("case {case_index} ({mode})");
        let mut state = create_guest_processor_state(ProcessorInitialState {
            architecture: Architecture::I386,
            instruction_pointer: MEM_BASE,
            stack_pointer: 0x400800,
            flags: 0x202,
            x87_control_word: 0x37f,
            mxcsr: 0x1f80,
            mxcsr_mask: 0xffff,
        })
        .expect("initial state valid");
        // The bespoke return-address runs never install their seed words
        // (the oracle programs carry them but leave registers zeroed).
        if !case.return_at_start {
            for (index, word) in case.words.iter().enumerate() {
                state.registers.set_word(index, *word);
            }
        }
        let mut memory = RegionMemory::new(case.code);
        let numeric = RecordingNumeric {
            log: RefCell::new(Vec::new()),
        };
        let mut cpu = I386Cpu::new(fast);
        let return_address = if case.return_at_start {
            Some(MEM_BASE)
        } else {
            None
        };
        let stop = cpu.run(&mut state, 40, return_address, &mut memory, &numeric, None);
        match (expected.kind, &stop) {
            ("budget", Execution::Budget { instructions }) => {
                assert_eq!(*instructions, expected.instructions, "{desc} budget count");
            }
            (
                "return",
                Execution::Return {
                    instructions,
                    address,
                },
            ) => {
                assert_eq!(*instructions, expected.instructions, "{desc} return count");
                assert_eq!(*address, expected.address, "{desc} return address");
            }
            (
                "halt",
                Execution::Halt {
                    instructions,
                    address,
                },
            ) => {
                assert_eq!(*instructions, expected.instructions, "{desc} halt count");
                assert_eq!(*address, expected.address, "{desc} halt address");
            }
            (
                "exception",
                Execution::MemoryException {
                    instructions,
                    fault,
                    detail,
                },
            ) => {
                assert_eq!(*instructions, expected.instructions, "{desc} memory count");
                assert_eq!(
                    fault.access.name(),
                    expected.memory_access,
                    "{desc} memory access"
                );
                assert_eq!(fault.address, expected.address, "{desc} memory address");
                assert_eq!(
                    fault.byte_length, expected.memory_length,
                    "{desc} memory length"
                );
                assert_eq!(detail, expected.memory_detail, "{desc} memory detail");
            }
            (
                "exception",
                Execution::ProcessorException {
                    instructions,
                    vector,
                    error_code,
                    instruction,
                    detail,
                },
            ) => {
                assert_eq!(
                    *instructions, expected.instructions,
                    "{desc} processor count"
                );
                assert_eq!(
                    *vector, expected.processor_vector,
                    "{desc} processor vector"
                );
                assert_eq!(
                    *error_code, expected.processor_code,
                    "{desc} processor code"
                );
                assert_eq!(
                    *instruction, expected.address,
                    "{desc} processor instruction"
                );
                assert_eq!(detail, expected.processor_detail, "{desc} processor detail");
            }
            (
                "unsupported",
                Execution::Unsupported {
                    instructions,
                    address,
                    bytes,
                    detail,
                },
            ) => {
                assert_eq!(
                    *instructions, expected.instructions,
                    "{desc} unsupported count"
                );
                assert_eq!(*address, expected.address, "{desc} unsupported address");
                assert_eq!(
                    bytes, expected.unsupported_bytes,
                    "{desc} unsupported bytes"
                );
                assert_eq!(
                    detail, expected.unsupported_detail,
                    "{desc} unsupported detail"
                );
            }
            (kind, other) => panic!("{desc}: expected {kind} stop, got {other:?}"),
        }
        assert_eq!(
            state.registers.checkpoint(),
            expected.final_registers,
            "{desc} final registers"
        );
        assert_eq!(state.flags.value(), expected.flags, "{desc} final flags");
        assert_eq!(
            state.instruction_pointer, expected.state_ip,
            "{desc} state IP"
        );
        assert_eq!(
            numeric.log.borrow().len(),
            expected.numeric_count,
            "{desc} numeric calls"
        );
        let digest = quake_foundation::sha256(&memory.data);
        assert_eq!(&digest, expected.mem_digest, "{desc} memory digest");
    }

    #[test]
    fn cpu_matches_oracle() {
        for (index, case) in CPU_CASES.iter().enumerate() {
            if let Some(expected) = &case.fast {
                run_case(case, index, true, expected);
            }
            if let Some(expected) = &case.generic {
                run_case(case, index, false, expected);
            }
        }
    }

    #[test]
    fn host_call_stops_run() {
        let mut state = create_guest_processor_state(ProcessorInitialState {
            architecture: Architecture::I386,
            instruction_pointer: MEM_BASE,
            stack_pointer: 0x400800,
            flags: 0x202,
            x87_control_word: 0x37f,
            mxcsr: 0x1f80,
            mxcsr_mask: 0xffff,
        })
        .expect("initial state valid");
        let mut memory = RegionMemory::new(&[0x90, 0xf4]);
        let numeric = RecordingNumeric {
            log: RefCell::new(Vec::new()),
        };
        let mut cpu = I386Cpu::new(false);
        let stop = cpu.run(
            &mut state,
            40,
            None,
            &mut memory,
            &numeric,
            Some(&|address| address == MEM_BASE),
        );
        assert_eq!(
            stop,
            Execution::HostCall {
                instructions: 0,
                address: MEM_BASE
            },
            "host call fires before the first instruction"
        );
    }

    #[test]
    fn null_fetch_address_faults() {
        let mut state = create_guest_processor_state(ProcessorInitialState {
            architecture: Architecture::I386,
            instruction_pointer: 0,
            stack_pointer: 0x400800,
            flags: 0x202,
            x87_control_word: 0x37f,
            mxcsr: 0x1f80,
            mxcsr_mask: 0xffff,
        })
        .expect("initial state valid");
        let mut memory = RegionMemory::new(&[0xf4]);
        let numeric = RecordingNumeric {
            log: RefCell::new(Vec::new()),
        };
        let mut cpu = I386Cpu::new(false);
        let stop = cpu.run(&mut state, 40, None, &mut memory, &numeric, None);
        match stop {
            Execution::MemoryException {
                instructions,
                fault,
                detail,
            } => {
                assert_eq!(instructions, 0);
                assert_eq!(fault.access, Access::Execute);
                assert_eq!(fault.address, 0);
                assert_eq!(fault.byte_length, 1);
                assert_eq!(detail, "execute at 0x0 (1 bytes): null guest address");
            }
            other => panic!("expected null-address memory exception, got {other:?}"),
        }
    }

    #[test]
    fn decode_cache_clears_reported() {
        let mut cpu = I386Cpu::new(true);
        assert_eq!(cpu.decode_cache_clears(), 0);
        for i in 0..262_145u64 {
            cpu.retain(i, i, vec![0x90]);
        }
        assert_eq!(
            cpu.decode_cache_clears(),
            1,
            "clearing at the 262144-entry limit is counted"
        );
    }
}
