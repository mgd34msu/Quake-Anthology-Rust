// SPDX-License-Identifier: GPL-2.0-or-later
//! Number-based i386 fast executor (predecoded instruction steps).
//! Port of `src/guest/x86/fast.ts` (`I386Fast`): each supported instruction
//! is predecoded once from its guarded bytes into a data instruction whose
//! execution mirrors `I386Cpu`'s BigInt semantics; anything else stays on
//! the generic path (`build` returns `None`).
//!
//! Rust shape: `build` predecodes bytes into the [`I386Instruction`] data
//! value (the TS closures become data with an `execute` method), and
//! [`I386Fast::execute`] performs the step, returning the next instruction
//! pointer. A step finishes every fault check before it writes registers or
//! flags, so a throw leaves the state intact (the TS invariant).
//!
//! The numeric (floating-point) delegate is a caller-provided
//! [`NumericTransport`]: it receives the same `NumericInstruction`-shaped
//! data the TS context carries (opcode, modrm, register index, prefix,
//! operand bits, operand), executes against the crate's x87/SSE dispatch,
//! and reports an outcome. Register/flags checkpointing around that call
//! mirrors the TS float-step behavior exactly.

use crate::guest_regs::{Architecture, ProcessorState};
use crate::x86_alu::{shift, signed_multiply, Flags as AluFlags, ShiftOperation};
use crate::x87::X87Memory;

/// Bridge: the arithmetic module's flag model (`x86_alu::Flags`) shares one
/// low word with the processor flags register; TS passes the register file
/// itself to `shift`/`signedMultiply`. Round-trip through the low word.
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

/// Word (u32) indices into the register file (2 words per register).
pub const EAX_WORD: usize = 0;
#[allow(dead_code)]
pub const ECX_WORD: usize = 2;
pub const EDX_WORD: usize = 4;
pub const ESP_WORD: usize = 8;
pub const EBP_WORD: usize = 10;
pub const ESI_WORD: usize = 12;
pub const EDI_WORD: usize = 14;

/// Errors a fast step can produce (`UnsupportedX86Instruction`,
/// `X86ProcessorFault`, `GuestMemoryFault`, and legacy-throw escapes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FastError {
    /// `X86ProcessorFault` (vector from the instruction that faulted):
    /// segment-limit faults (13 general, 12 stack) and numeric exceptions.
    Fault { vector: u8, detail: &'static str },
    /// `UnsupportedX86Instruction` (the detail text the numeric engine
    /// returned).
    Unsupported(&'static str),
    /// `GuestMemoryFault` (unmapped range or null address).
    Memory(crate::x87::X87Error),
    /// Errors raised inside the numeric transport (pending x87 faults, etc.).
    Numeric(crate::x87::X87Error),
}

impl std::fmt::Display for FastError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Fault { vector, detail } => write!(f, "Processor fault {vector}: {detail}"),
            Self::Unsupported(detail) => write!(f, "Unsupported x86 instruction: {detail}"),
            Self::Memory(error) => write!(f, "Guest memory fault: {error}"),
            Self::Numeric(error) => write!(f, "Numeric fault: {error}"),
        }
    }
}

impl std::error::Error for FastError {}

/// Numeric instruction produced by floating-point (D8–DF) predecodes —
/// the full `NumericInstruction` mirror (`contracts.ts`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumericInstruction {
    pub opcode: u8,
    pub secondary_opcode: Option<u8>,
    pub modrm: Option<u8>,
    pub register_index: u8,
    pub operand: Option<NumericOperand>,
    /// `"none" | "66" | "f2" | "f3"`.
    pub prefix: u8,
    pub operand_bits: u8,
    pub immediate: Option<u8>,
}

/// Operand of a numeric instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumericOperand {
    Register(u8),
    Memory(u64),
}

/// Numeric instruction over the generic path uses the full
/// `NumericInstruction` shape (prefixes, immediate, operand bits).
impl NumericInstruction {
    pub fn simple(opcode: u8, register_index: u8, operand: Option<NumericOperand>) -> Self {
        Self {
            opcode,
            secondary_opcode: None,
            modrm: None,
            register_index,
            operand,
            prefix: 0,
            operand_bits: 0,
            immediate: None,
        }
    }
}

/// Outcome of a numeric transport call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NumericOutcome {
    Executed,
    Unsupported(&'static str),
    Exception { vector: u8, detail: &'static str },
}

/// Delegate for floating-point steps: executes one numeric instruction
/// against the processor state (its x87/SIMD slices and memory).
pub trait NumericTransport {
    fn execute_numeric(
        &self,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        instruction: &NumericInstruction,
    ) -> Result<NumericOutcome, crate::x87::X87Error>;
}

/// Byte cursor over an instruction's guarded bytes (reads past the end
/// yield 0, matching the TS `Cursor`).
struct Cursor<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    fn at(&self, offset: usize) -> u8 {
        self.bytes.get(offset).copied().unwrap_or_default()
    }

    fn u8(&mut self) -> u8 {
        let value = self.at(self.position);
        self.position += 1;
        value
    }

    fn s8(&mut self) -> i8 {
        self.u8() as i8
    }

    fn u16(&mut self) -> u16 {
        let value = self.at(self.position) as u16 | (self.at(self.position + 1) as u16) << 8;
        self.position += 2;
        value
    }

    fn u32(&mut self) -> u32 {
        let value = self.at(self.position) as u32
            | (self.at(self.position + 1) as u32) << 8
            | (self.at(self.position + 2) as u32) << 16
            | (self.at(self.position + 3) as u32) << 24;
        self.position += 4;
        value
    }
}

/// Effective-address specification captured at predecode time.
/// Execution computes the address fresh from the register words, so the
/// instruction stays correct when registers are reused across steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EaSpec {
    /// Absolute disp32 (`[disp32]`).
    Absolute(u32),
    /// base register word + signed offset(s); offset defaults to 0.
    Based { base: usize, offset: i32 },
    /// index register word × scale + offset (no base).
    Indexed {
        index: usize,
        scale: u32,
        offset: i32,
    },
    /// base + index × scale + offset.
    Both {
        base: usize,
        index: usize,
        scale: u32,
        offset: i32,
    },
}

/// A parsed ModRM operand pair (parsed fields + effective-address slot).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedModrm {
    /// Register field (0–7).
    pub reg: u8,
    /// r/m field (0–7) as decoded.
    pub rm: u8,
    /// mod field (0–3).
    pub mode: u8,
    /// Effective-address spec (`None` for register-direct).
    pub ea: Option<EaSpec>,
    /// Segment register select: 0 = DS, 1 = SS.
    pub seg: u8,
    /// Byte position after the ModRM (+SIB/displacement).
    pub end: usize,
}

/// An operand slot referencing either memory (via [`EaSpec`]) or a register
/// word + byte-shift (the TS `Rm`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rm {
    pub ea: Option<EaSpec>,
    pub seg: u8,
    /// Word index into the register file (register `* 2`).
    pub idx: usize,
    /// Extra byte shift for high-byte (AH/CH/DH/BH) registers.
    pub sh: u8,
}

impl Rm {
    const fn accumulator() -> Self {
        Self {
            ea: None,
            seg: 0,
            idx: EAX_WORD,
            sh: 0,
        }
    }
}

/// One predecoded instruction: data + [`I386Fast::execute`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum I386Instruction {
    /// ALU on r/m, result register → r/m (`0x00–0x3d` form 0/1).
    AluRmRegNew {
        operation: u8,
        rm: Rm,
        register: Rm,
        size: u8,
    },
    /// ALU on r/m, result r/m ← reg (`0x00–0x3d` form 2/3).
    AluRegRm {
        operation: u8,
        rm: Rm,
        register: Rm,
        size: u8,
    },
    /// ALU accumulator, immediate operand (`0x04–0x3d` form 4/5).
    AluAccImm {
        operation: u8,
        writes: bool,
        size: u8,
        immediate: u32,
    },
    /// INC/DEC register (nothing else touched; carry preserved).
    IncDec { decrement: bool, word: usize },
    /// PUSH register.
    PushReg { word: usize },
    /// POP register.
    PopReg { word: usize },
    /// Jcc rel8.
    Jcc8 { code: u8, target: u32 },
    /// MOV r8, imm8 (B0–B7, via register+shift slot).
    MovR8Imm { rm: Rm, value: u8 },
    /// MOV reg, imm32 (B8–BF).
    MovRegImm32 { word: usize, value: u32 },
    /// PUSH imm (68 imm32 / 6A imm8 sign-extended).
    PushImm { value: u32 },
    /// IMUL r/m, regs, imm (69 imm32 / 6B imm8).
    ImulImm {
        rm: Rm,
        reg_word: usize,
        immediate: i32,
    },
    /// Group 80–83 (ALU immediate on r/m; operation 7 = CMP, no write).
    GroupImm {
        writes: bool,
        rm: Rm,
        size: u8,
        operation: u8,
        immediate: u32,
    },
    /// TEST r/m, reg.
    TestModrm { rm: Rm, register: Rm, size: u8 },
    /// MOV r/m ← reg.
    MovStore { rm: Rm, register: Rm, size: u8 },
    /// MOV reg ← r/m.
    MovLoad { rm: Rm, register: Rm, size: u8 },
    /// LEA reg, [ea].
    Lea { rm: Rm, reg_word: usize },
    /// NOP.
    Nop,
    /// CWDE.
    Cwde,
    /// CDQ.
    Cdq,
    /// MOV accumulator, moffs.
    MoffsLoad { address: u32, size: u8 },
    /// MOV moffs, accumulator.
    MoffsStore { address: u32, size: u8 },
    /// String ops: 0 movs, 1 stos, 2 lods (REP-prefixed repeat loops).
    StringOp { kind: u8, wide: bool, repeat: bool },
    /// TEST accumulator, imm.
    TestAcc { size: u8, immediate: u32 },
    /// Shift group C0/C1/D0/D1/D2/D3.
    Shift {
        operation: ShiftOperation,
        rm: Rm,
        size: u8,
        count_kind: u8,
        count: u8,
    },
    /// RET (adjustment 0 for C3, imm16 for C2).
    Ret { adjustment: u32 },
    /// MOV r/m, imm (C6/C7).
    MovImm { rm: Rm, size: u8, value: u32 },
    /// LEAVE.
    Leave,
    /// CALL rel32.
    Call { target: u32 },
    /// JMP rel32.
    Jmp { target: u32 },
    /// JMP rel8.
    JmpShort { target: u32 },
    /// CMC.
    Cmc,
    /// CLC.
    Clc,
    /// STC.
    Stc,
    /// CLD.
    Cld,
    /// STD.
    Std,
    /// F6/F7 groups: 0 TEST imm, 1 NOT, 2 NEG.
    GroupF6 {
        group: u8,
        rm: Rm,
        size: u8,
        immediate: u32,
    },
    /// FF /1 DEC /0 INC (preserve carry).
    FfIncDec { decrement: bool, rm: Rm },
    /// FF /2 CALL rm.
    FfCall { rm: Rm },
    /// FF /4 JMP rm.
    FfJmp { rm: Rm },
    /// FF /6 PUSH rm.
    FfPush { rm: Rm },
    /// 0F 80–8F Jcc rel32.
    Jcc32 { code: u8, target: u32 },
    /// 0F 90–9F SETcc.
    SetCc { rm: Rm, code: u8 },
    /// 0F 40–4F CMOVcc.
    Cmov { rm: Rm, reg_word: usize, code: u8 },
    /// 0F B6/B7/BE/BF MOVZX/MOVSX.
    MovZxSx {
        rm: Rm,
        reg_word: usize,
        source_size: u8,
        signed: bool,
    },
    /// 0F AF IMUL reg, r/m.
    ImulReg { rm: Rm, reg_word: usize },
    /// D8–DF floating delegation (modrm parsed fields + instruction address).
    Floating {
        opcode: u8,
        parsed: ParsedModrm,
        ip: u32,
    },
}

/// Predecoded i386 fast executor. `create` requires the i386 architecture;
/// otherwise the generic interpreter executes the instruction.
#[derive(Debug, Default)]
pub struct I386Fast;

const SHIFT_NAMES: [ShiftOperation; 8] = [
    ShiftOperation::Rol,
    ShiftOperation::Ror,
    ShiftOperation::Rcl,
    ShiftOperation::Rcr,
    ShiftOperation::Shl,
    ShiftOperation::Shr,
    ShiftOperation::Shl,
    ShiftOperation::Sar,
];

fn parity(byte: u32) -> u32 {
    let mut byte = byte & 0xff;
    byte ^= byte >> 4;
    ((0x9669 >> (byte & 15)) & 1) << 2
}

/// Parsed modrm plus its operand pair (the TS `{ parsed, rm, register }`).
struct DecodedModrm {
    parsed: ParsedModrm,
    rm: Rm,
    register: Rm,
}

impl I386Fast {
    pub fn new() -> Self {
        Self
    }

    /// TS `I386Fast.create` eligibility: the fast engine only runs in i386
    /// mode (the managed-register/monolithic checks are type-level in Rust).
    pub fn is_eligible(architecture: Architecture) -> bool {
        architecture == Architecture::I386
    }

    fn word(state: &ProcessorState, index: usize) -> u32 {
        state.registers.word(index)
    }

    fn set_word(state: &mut ProcessorState, index: usize, value: u32) {
        state.registers.set_word(index, value);
    }

    fn get_rm(
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        rm: &Rm,
        address: u32,
        size: u8,
    ) -> Result<u32, FastError> {
        if rm.ea.is_some() {
            return Self::load(memory, address, size, rm.seg);
        }
        let value = Self::word(state, rm.idx);
        Ok(match size {
            4 => value,
            2 => value & 0xffff,
            _ => (value >> rm.sh) & 0xff,
        })
    }

    fn put_rm(
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        rm: &Rm,
        address: u32,
        size: u8,
        value: u32,
    ) -> Result<(), FastError> {
        if rm.ea.is_some() {
            return Self::store(memory, address, size, rm.seg, value);
        }
        let old = Self::word(state, rm.idx);
        let next = match size {
            4 => value,
            2 => (old & 0xffff_0000) | (value & 0xffff),
            _ => (old & !(0xff << rm.sh)) | ((value & 0xff) << rm.sh),
        };
        Self::set_word(state, rm.idx, next);
        Ok(())
    }

    fn segment_fault(segment: u8) -> FastError {
        FastError::Fault {
            vector: if segment == 1 { 12 } else { 13 },
            detail: if segment == 1 {
                "ss segment limit exceeded"
            } else {
                "ds segment limit exceeded"
            },
        }
    }

    /// TS `guestAddress` rule: a null address faults before mapping checks
    /// (`memory.pointer(0n)` returns null).
    fn guest_address(access: crate::x87::Access, address: u64, size: u8) -> Result<u64, FastError> {
        if address == 0 {
            return Err(FastError::Memory(crate::x87::X87Error::MemoryFault(
                crate::x87::MemoryFaultInfo::null(access, size as u64),
            )));
        }
        Ok(address)
    }

    fn load(
        memory: &mut dyn X87Memory,
        address: u32,
        size: u8,
        segment: u8,
    ) -> Result<u32, FastError> {
        if (address as u64) > 0x1_0000_0000 - size as u64 {
            return Err(Self::segment_fault(segment));
        }
        let address = Self::guest_address(crate::x87::Access::Read, address as u64, size)?;
        let bytes = memory
            .copy(address, size as usize)
            .map_err(FastError::Memory)?;
        Ok(match size {
            4 => u32::from_le_bytes(bytes[0..4].try_into().unwrap()),
            2 => u16::from_le_bytes(bytes[0..2].try_into().unwrap()) as u32,
            _ => bytes[0] as u32,
        })
    }

    fn store(
        memory: &mut dyn X87Memory,
        address: u32,
        size: u8,
        segment: u8,
        value: u32,
    ) -> Result<(), FastError> {
        if (address as u64) > 0x1_0000_0000 - size as u64 {
            return Err(Self::segment_fault(segment));
        }
        let address = Self::guest_address(crate::x87::Access::Write, address as u64, size)?;
        let bytes: [u8; 4] = value.to_le_bytes();
        memory
            .write(address, &bytes[..size as usize])
            .map_err(FastError::Memory)?;
        Ok(())
    }

    fn probe_write(
        memory: &mut dyn X87Memory,
        address: u32,
        size: u8,
        segment: u8,
    ) -> Result<(), FastError> {
        if (address as u64) > 0x1_0000_0000 - size as u64 {
            return Err(Self::segment_fault(segment));
        }
        let address = Self::guest_address(crate::x87::Access::Write, address as u64, size)?;
        // The copy probe faults as a read; TS `checkWrite` reports the write
        // access, so rewrite the access on the fault payload.
        memory
            .copy(address, size as usize)
            .map_err(|error| match error {
                crate::x87::X87Error::MemoryFault(mut info) => {
                    info.access = crate::x87::Access::Write;
                    FastError::Memory(crate::x87::X87Error::MemoryFault(info))
                }
                other => FastError::Memory(other),
            })?;
        Ok(())
    }

    fn push(
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        value: u32,
    ) -> Result<(), FastError> {
        let pointer = Self::word(state, ESP_WORD).wrapping_sub(4);
        Self::set_word(state, ESP_WORD, pointer);
        Self::store(memory, pointer, 4, 1, value)
    }

    fn pop(state: &mut ProcessorState, memory: &mut dyn X87Memory) -> Result<u32, FastError> {
        let pointer = Self::word(state, ESP_WORD);
        let value = Self::load(memory, pointer, 4, 1)?;
        Self::set_word(state, ESP_WORD, pointer.wrapping_add(4));
        Ok(value)
    }

    /// Deferred-commit ALU: computes flags into `flags_next`, committing
    /// only via `commit` after the instruction's last possible fault.
    /// Returns the masked result. Mirrors `#alu` (number semantics) exactly;
    /// the incoming carry and the untouched-bits merge both read the
    /// *currently committed* low word, as in TS.
    fn alu(
        state: &ProcessorState,
        flags_next: &mut u32,
        operation: u8,
        a: u32,
        b: u32,
        wide: bool,
    ) -> u32 {
        let low = state.flags.low_word();
        let sign: u32 = if wide { 0x8000_0000 } else { 0x80 };
        let full: i64;
        let mut bits: u32 = 0;
        let mut mask: u32 = 0x8d5;
        let (a, b) = (a as i64, b as i64);
        match operation {
            0 | 2 => {
                let incoming = if operation == 2 { (low & 1) as i64 } else { 0 };
                full = a + b + incoming;
                if full >= (if wide { 0x1_0000_0000 } else { 0x100 }) {
                    bits |= 1;
                }
                if ((!(a ^ b)) & (a ^ full) & sign as i64) != 0 {
                    bits |= 0x800;
                }
                if (a & 15) + (b & 15) + incoming > 15 {
                    bits |= 0x10;
                }
            }
            3 | 5 | 7 => {
                let incoming = if operation == 3 { (low & 1) as i64 } else { 0 };
                full = a - b - incoming;
                if full < 0 {
                    bits |= 1;
                }
                if ((a ^ b) & (a ^ full) & sign as i64) != 0 {
                    bits |= 0x800;
                }
                if (a & 15) < (b & 15) + incoming {
                    bits |= 0x10;
                }
            }
            4 | 8 => {
                full = a & b;
                mask = 0x8c5;
            }
            1 => {
                full = a | b;
                mask = 0x8c5;
            }
            _ => {
                full = a ^ b;
                mask = 0x8c5;
            }
        }
        let result = if wide {
            full as u32
        } else {
            (full & 0xff) as u32
        };
        bits |= if result == 0 { 0x40 } else { 0 }
            | if (result & sign) != 0 { 0x80 } else { 0 }
            | parity(result & 0xff);
        *flags_next = (low & !mask) | bits;
        result
    }

    /// Commit the deferred flags (`#commit`).
    fn commit(state: &mut ProcessorState, flags_next: u32) {
        state.flags.write_low_word(flags_next);
    }

    fn ea_of(state: &ProcessorState, spec: &EaSpec) -> u32 {
        match spec {
            EaSpec::Absolute(value) => *value,
            EaSpec::Based { base, offset } => Self::word(state, *base).wrapping_add(*offset as u32),
            EaSpec::Indexed {
                index,
                scale,
                offset,
            } => Self::word(state, *index)
                .wrapping_mul(*scale)
                .wrapping_add(*offset as u32),
            EaSpec::Both {
                base,
                index,
                scale,
                offset,
            } => Self::word(state, *base)
                .wrapping_add(Self::word(state, *index).wrapping_mul(*scale))
                .wrapping_add(*offset as u32),
        }
    }

    fn address_of(state: &ProcessorState, rm: &Rm) -> u32 {
        match &rm.ea {
            None => 0,
            Some(spec) => Self::ea_of(state, spec),
        }
    }

    /// TS `#parse`: grows from the byte stream; short or missing bytes
    /// return null (generic path). Reads past the end yield zero bytes,
    /// exactly like `#parse`'s `at()` accessor.
    fn parse(bytes: &[u8], position: usize) -> Option<ParsedModrm> {
        let byte = *bytes.get(position)?;
        let mode = byte >> 6;
        let reg = (byte >> 3) & 7;
        let rm = byte & 7;
        if mode == 3 {
            return Some(ParsedModrm {
                reg,
                rm,
                mode,
                ea: None,
                seg: 0,
                end: position + 1,
            });
        }
        let mut cursor = position + 1;
        let mut base: i32 = -1;
        let mut index: i32 = -1;
        let mut scale: u32 = 1;
        let mut displacement: i32 = 0;
        let mut stack = false;
        let at = |offset: usize| bytes.get(offset).copied().unwrap_or_default() as i64;
        let signed8 = |offset: usize| -> i32 {
            let value = at(offset) as u8;
            (value as i32) << 24 >> 24
        };
        let word32 = |offset: usize| -> i32 {
            (at(offset) | (at(offset + 1) << 8) | (at(offset + 2) << 16) | (at(offset + 3) << 24))
                as i32
        };
        if rm == 4 {
            let sib = *bytes.get(cursor)?;
            cursor += 1;
            let sib_index = (sib >> 3) & 7;
            let sib_base = sib & 7;
            if sib_index != 4 {
                index = (sib_index * 2) as i32;
                scale = 1 << (sib >> 6);
            }
            if sib_base == 5 && mode == 0 {
                displacement = word32(cursor);
                cursor += 4;
            } else {
                base = (sib_base * 2) as i32;
                stack = sib_base == 4 || sib_base == 5;
            }
        } else if rm == 5 && mode == 0 {
            displacement = word32(cursor);
            cursor += 4;
        } else {
            base = (rm * 2) as i32;
            stack = rm == 5;
        }
        if mode == 1 {
            displacement += signed8(cursor);
            cursor += 1;
        } else if mode == 2 {
            displacement += word32(cursor);
            cursor += 4;
        }
        let offset = displacement;
        let ea = Some(match (base, index) {
            (b, -1) if b < 0 => EaSpec::Absolute(offset as u32),
            (b, -1) => {
                if offset == 0 {
                    EaSpec::Based {
                        base: b as usize,
                        offset: 0,
                    } /* placeholder, re-shaped below */
                } else {
                    EaSpec::Based {
                        base: b as usize,
                        offset,
                    }
                }
            }
            (-1, i) => EaSpec::Indexed {
                index: i as usize,
                scale,
                offset,
            },
            (b, i) => EaSpec::Both {
                base: b as usize,
                index: i as usize,
                scale,
                offset,
            },
        });
        // offset==0 and single-base collapse: TS emits `w[base]` directly.
        // Keep the enum form (wrapping add of 0 is identical).
        Some(ParsedModrm {
            reg,
            rm,
            mode,
            ea,
            seg: if stack { 1 } else { 0 },
            end: cursor,
        })
    }

    fn rm_of(parsed: &ParsedModrm, wide: bool) -> Rm {
        Rm {
            ea: if parsed.mode == 3 { None } else { parsed.ea },
            seg: parsed.seg,
            idx: if wide {
                parsed.rm as usize * 2
            } else {
                (parsed.rm & 3) as usize * 2
            },
            sh: if !wide && (parsed.rm & 4) != 0 { 8 } else { 0 },
        }
    }

    fn modrm(bytes: &[u8], position: usize, wide: bool) -> Option<DecodedModrm> {
        let parsed = Self::parse(bytes, position)?;
        let rm = Self::rm_of(&parsed, wide);
        let register = Self::rm_of(
            &ParsedModrm {
                mode: 3,
                rm: parsed.reg,
                ..parsed
            },
            wide,
        );
        Some(DecodedModrm {
            parsed,
            rm,
            register,
        })
    }

    /// TS `build(bytes, ip)`: predecode one instruction or return null when
    /// the generic interpreter must execute it.
    pub fn build(&self, bytes: &[u8], ip: u32) -> Option<I386Instruction> {
        if ip as u64 + bytes.len() as u64 > 0x1_0000_0000 {
            return None;
        }
        let mut cursor = Cursor::new(bytes);
        let next = ip.wrapping_add(bytes.len() as u32);
        let mut op = cursor.u8();
        let mut repeat = false;
        if op == 0xf3 {
            repeat = true;
            op = cursor.u8();
        }
        let instruction = Self::decode(&mut cursor, op, repeat, ip, next);
        instruction.filter(|_| cursor.position == bytes.len())
    }

    /// TS `#decode`.
    fn decode(
        cursor: &mut Cursor,
        op: u8,
        repeat: bool,
        _ip: u32,
        next: u32,
    ) -> Option<I386Instruction> {
        if repeat && ![0xa4, 0xa5, 0xaa, 0xab].contains(&op) {
            return None;
        }
        if op <= 0x3d && (op & 7) <= 5 {
            let operation = op >> 3;
            let form = op & 7;
            let wide = (form & 1) == 1;
            let writes = operation != 7;
            let size = if wide { 4 } else { 1 };
            if form <= 3 {
                // `bytes` after the opcode: parse from the cursor position.
                let decoded = Self::modrm(cursor.bytes, cursor.position, wide)?;
                // Advance the cursor to the end of the modrm like `#modrm`.
                cursor.position = decoded.parsed.end;
                let (rm, register) = (decoded.rm, decoded.register);
                if form < 2 {
                    return Some(I386Instruction::AluRmRegNew {
                        operation,
                        rm,
                        register,
                        size,
                    });
                }
                return Some(I386Instruction::AluRegRm {
                    operation,
                    rm,
                    register,
                    size,
                });
            }
            let immediate = if wide {
                cursor.u32()
            } else {
                cursor.u8() as u32
            };
            return Some(I386Instruction::AluAccImm {
                operation,
                writes,
                size,
                immediate,
            });
        }
        if (0x40..=0x4f).contains(&op) {
            return Some(I386Instruction::IncDec {
                decrement: op >= 0x48,
                word: (op & 7) as usize * 2,
            });
        }
        if (0x50..=0x57).contains(&op) {
            return Some(I386Instruction::PushReg {
                word: (op & 7) as usize * 2,
            });
        }
        if (0x58..=0x5f).contains(&op) {
            return Some(I386Instruction::PopReg {
                word: (op & 7) as usize * 2,
            });
        }
        if (0x70..=0x7f).contains(&op) {
            let target = next.wrapping_add(cursor.s8() as u32);
            return Some(I386Instruction::Jcc8 {
                code: op & 15,
                target,
            });
        }
        if (0xb0..=0xb7).contains(&op) {
            let rm = Self::rm_of(
                &ParsedModrm {
                    reg: 0,
                    rm: op & 7,
                    mode: 3,
                    ea: None,
                    seg: 0,
                    end: 0,
                },
                false,
            );
            let value = cursor.u8();
            return Some(I386Instruction::MovR8Imm { rm, value });
        }
        if (0xb8..=0xbf).contains(&op) {
            let word = (op & 7) as usize * 2;
            let value = cursor.u32();
            return Some(I386Instruction::MovRegImm32 { word, value });
        }
        if (0xd8..=0xdf).contains(&op) {
            let position = cursor.position;
            let parsed = Self::parse(cursor.bytes, position)?;
            cursor.position = parsed.end;
            return Some(I386Instruction::Floating {
                opcode: op,
                parsed,
                ip: _ip,
            });
        }
        if op == 0x0f {
            let extended = cursor.u8();
            return Self::decode_extended(cursor, extended, next);
        }
        match op {
            0x68 => {
                let value = cursor.u32();
                Some(I386Instruction::PushImm { value })
            }
            0x6a => {
                let value = cursor.s8() as u32;
                Some(I386Instruction::PushImm { value })
            }
            0x69 | 0x6b => {
                let decoded = Self::modrm(cursor.bytes, cursor.position, true)?;
                cursor.position = decoded.parsed.end;
                let immediate = if op == 0x6b {
                    cursor.s8() as i32
                } else {
                    cursor.u32() as i32
                };
                Some(I386Instruction::ImulImm {
                    rm: decoded.rm,
                    reg_word: decoded.parsed.reg as usize * 2,
                    immediate,
                })
            }
            0x80..=0x83 => {
                let wide = op == 0x81 || op == 0x83;
                let decoded = Self::modrm(cursor.bytes, cursor.position, wide)?;
                cursor.position = decoded.parsed.end;
                let immediate = if op == 0x83 {
                    cursor.s8() as u32
                } else if wide {
                    cursor.u32()
                } else {
                    cursor.u8() as u32
                };
                let writes = decoded.parsed.reg != 7;
                Some(I386Instruction::GroupImm {
                    writes,
                    rm: decoded.rm,
                    size: if wide { 4 } else { 1 },
                    operation: decoded.parsed.reg,
                    immediate,
                })
            }
            0x84 | 0x85 => {
                let wide = op == 0x85;
                let decoded = Self::modrm(cursor.bytes, cursor.position, wide)?;
                cursor.position = decoded.parsed.end;
                Some(I386Instruction::TestModrm {
                    rm: decoded.rm,
                    register: decoded.register,
                    size: if wide { 4 } else { 1 },
                })
            }
            0x88..=0x8b => {
                let wide = (op & 1) == 1;
                let decoded = Self::modrm(cursor.bytes, cursor.position, wide)?;
                cursor.position = decoded.parsed.end;
                let size = if wide { 4 } else { 1 };
                if op < 0x8a {
                    Some(I386Instruction::MovStore {
                        rm: decoded.rm,
                        register: decoded.register,
                        size,
                    })
                } else {
                    Some(I386Instruction::MovLoad {
                        rm: decoded.rm,
                        register: decoded.register,
                        size,
                    })
                }
            }
            0x8d => {
                let decoded = Self::modrm(cursor.bytes, cursor.position, true)?;
                cursor.position = decoded.parsed.end;
                decoded.rm.ea?;
                Some(I386Instruction::Lea {
                    rm: decoded.rm,
                    reg_word: decoded.parsed.reg as usize * 2,
                })
            }
            0x90 => Some(I386Instruction::Nop),
            0x98 => Some(I386Instruction::Cwde),
            0x99 => Some(I386Instruction::Cdq),
            0xa0..=0xa3 => {
                let size = if (op & 1) == 1 { 4 } else { 1 };
                let address = cursor.u32();
                if op < 0xa2 {
                    Some(I386Instruction::MoffsLoad { address, size })
                } else {
                    Some(I386Instruction::MoffsStore { address, size })
                }
            }
            0xa4 | 0xa5 | 0xaa | 0xab => {
                let kind = if op == 0xaa || op == 0xab { 1 } else { 0 };
                let wide = (op & 1) == 1;
                Some(I386Instruction::StringOp { kind, wide, repeat })
            }
            0xac | 0xad => {
                let wide = (op & 1) == 1;
                Some(I386Instruction::StringOp {
                    kind: 2,
                    wide,
                    repeat,
                })
            }
            0xa8 | 0xa9 => {
                let wide = op == 0xa9;
                let immediate = if wide {
                    cursor.u32()
                } else {
                    cursor.u8() as u32
                };
                Some(I386Instruction::TestAcc {
                    size: if wide { 4 } else { 1 },
                    immediate,
                })
            }
            0xc0 | 0xc1 | 0xd0 | 0xd1 | 0xd2 | 0xd3 => {
                let wide = (op & 1) == 1;
                let decoded = Self::modrm(cursor.bytes, cursor.position, wide)?;
                cursor.position = decoded.parsed.end;
                let operation = SHIFT_NAMES[decoded.parsed.reg as usize];
                let (count_kind, count) = if op < 0xd0 {
                    (0u8, cursor.u8())
                } else if op < 0xd2 {
                    (1u8, 1u8)
                } else {
                    (2u8, 0u8)
                };
                Some(I386Instruction::Shift {
                    operation,
                    rm: decoded.rm,
                    size: if wide { 4 } else { 1 },
                    count_kind,
                    count,
                })
            }
            0xc2 | 0xc3 => {
                let adjustment = if op == 0xc2 { cursor.u16() as u32 } else { 0 };
                Some(I386Instruction::Ret { adjustment })
            }
            0xc6 | 0xc7 => {
                let wide = op == 0xc7;
                let decoded = Self::modrm(cursor.bytes, cursor.position, wide)?;
                cursor.position = decoded.parsed.end;
                if decoded.parsed.reg != 0 {
                    return None;
                }
                let value = if wide {
                    cursor.u32()
                } else {
                    cursor.u8() as u32
                };
                Some(I386Instruction::MovImm {
                    rm: decoded.rm,
                    size: if wide { 4 } else { 1 },
                    value,
                })
            }
            0xc9 => Some(I386Instruction::Leave),
            0xe8 => {
                let target = next.wrapping_add(cursor.u32());
                Some(I386Instruction::Call { target })
            }
            0xe9 => {
                let target = next.wrapping_add(cursor.u32());
                Some(I386Instruction::Jmp { target })
            }
            0xeb => {
                let target = next.wrapping_add(cursor.s8() as u32);
                Some(I386Instruction::JmpShort { target })
            }
            0xf5 => Some(I386Instruction::Cmc),
            0xf6 | 0xf7 => {
                let wide = op == 0xf7;
                let decoded = Self::modrm(cursor.bytes, cursor.position, wide)?;
                cursor.position = decoded.parsed.end;
                let group = decoded.parsed.reg;
                let immediate = if group == 0 || group == 1 {
                    if wide {
                        cursor.u32()
                    } else {
                        cursor.u8() as u32
                    }
                } else {
                    0
                };
                let kind = match group {
                    0 | 1 => 0,
                    2 => 1,
                    3 => 2,
                    _ => return None,
                };
                Some(I386Instruction::GroupF6 {
                    group: kind,
                    rm: decoded.rm,
                    size: if wide { 4 } else { 1 },
                    immediate,
                })
            }
            0xf8 => Some(I386Instruction::Clc),
            0xf9 => Some(I386Instruction::Stc),
            0xfc => Some(I386Instruction::Cld),
            0xfd => Some(I386Instruction::Std),
            0xff => {
                let decoded = Self::modrm(cursor.bytes, cursor.position, true)?;
                cursor.position = decoded.parsed.end;
                match decoded.parsed.reg {
                    0 => Some(I386Instruction::FfIncDec {
                        decrement: false,
                        rm: decoded.rm,
                    }),
                    1 => Some(I386Instruction::FfIncDec {
                        decrement: true,
                        rm: decoded.rm,
                    }),
                    2 => Some(I386Instruction::FfCall { rm: decoded.rm }),
                    4 => Some(I386Instruction::FfJmp { rm: decoded.rm }),
                    6 => Some(I386Instruction::FfPush { rm: decoded.rm }),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Execute a predecoded step: mutate state/memory, return next IP.
    pub fn execute(
        &self,
        instruction: &I386Instruction,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        numeric: &dyn NumericTransport,
        next_ip: u32,
    ) -> Result<u32, FastError> {
        let mut flags_next: u32;
        match instruction {
            I386Instruction::AluRmRegNew {
                operation,
                rm,
                register,
                size,
            } => {
                let address = Self::address_of(state, rm);
                let right = Self::get_rm(state, memory, register, 0, *size)?;
                let left = Self::get_rm(state, memory, rm, address, *size)?;
                flags_next = 0;
                let result = Self::alu(state, &mut flags_next, *operation, left, right, *size == 4);
                if *operation != 7 {
                    Self::put_rm(state, memory, rm, address, *size, result)?;
                }
                Self::commit(state, flags_next);
                Ok(next_ip)
            }
            I386Instruction::AluRegRm {
                operation,
                rm,
                register,
                size,
            } => {
                let address = Self::address_of(state, rm);
                let right = Self::get_rm(state, memory, rm, address, *size)?;
                let left = Self::get_rm(state, memory, register, 0, *size)?;
                flags_next = 0;
                let result = Self::alu(state, &mut flags_next, *operation, left, right, *size == 4);
                if *operation != 7 {
                    Self::put_rm(state, memory, register, 0, *size, result)?;
                }
                Self::commit(state, flags_next);
                Ok(next_ip)
            }
            I386Instruction::AluAccImm {
                operation,
                writes,
                size,
                immediate,
            } => {
                flags_next = 0;
                let result = Self::alu(
                    state,
                    &mut flags_next,
                    *operation,
                    Self::word(state, EAX_WORD),
                    *immediate,
                    *size == 4,
                );
                if *writes {
                    Self::put_rm(state, memory, &Rm::accumulator(), 0, *size, result)?;
                }
                Self::commit(state, flags_next);
                Ok(next_ip)
            }
            I386Instruction::IncDec { decrement, word } => {
                let carry = state.flags.low_word() & 1;
                flags_next = 0;
                let value = Self::alu(
                    state,
                    &mut flags_next,
                    if *decrement { 5 } else { 0 },
                    Self::word(state, *word),
                    1,
                    true,
                );
                Self::set_word(state, *word, value);
                flags_next = (flags_next & !1) | carry;
                Self::commit(state, flags_next);
                Ok(next_ip)
            }
            I386Instruction::PushReg { word } => {
                Self::push(state, memory, Self::word(state, *word))?;
                Ok(next_ip)
            }
            I386Instruction::PopReg { word } => {
                let value = Self::pop(state, memory)?;
                Self::set_word(state, *word, value);
                Ok(next_ip)
            }
            I386Instruction::Jcc8 { code, target } => {
                Ok(if Self::condition(state.flags.low_word(), *code) {
                    *target
                } else {
                    next_ip
                })
            }
            I386Instruction::MovR8Imm { rm, value } => {
                Self::put_rm(state, memory, rm, 0, 1, *value as u32)?;
                Ok(next_ip)
            }
            I386Instruction::MovRegImm32 { word, value } => {
                Self::set_word(state, *word, *value);
                Ok(next_ip)
            }
            I386Instruction::PushImm { value } => {
                Self::push(state, memory, *value)?;
                Ok(next_ip)
            }
            I386Instruction::ImulImm {
                rm,
                reg_word,
                immediate,
            } => {
                let address = Self::address_of(state, rm);
                let value = Self::get_rm(state, memory, rm, address, 4)?;
                let result = bridge_imul(state, 32, value as u64, *immediate as i64 as u64);
                Self::set_word(state, *reg_word, result as u32);
                Ok(next_ip)
            }
            I386Instruction::GroupImm {
                writes,
                rm,
                size,
                operation,
                immediate,
            } => {
                let address = Self::address_of(state, rm);
                let left = Self::get_rm(state, memory, rm, address, *size)?;
                flags_next = 0;
                let result = Self::alu(
                    state,
                    &mut flags_next,
                    *operation,
                    left,
                    *immediate,
                    *size == 4,
                );
                if *writes {
                    Self::put_rm(state, memory, rm, address, *size, result)?;
                }
                Self::commit(state, flags_next);
                Ok(next_ip)
            }
            I386Instruction::TestModrm { rm, register, size } => {
                let address = Self::address_of(state, rm);
                let right = Self::get_rm(state, memory, register, 0, *size)?;
                let left = Self::get_rm(state, memory, rm, address, *size)?;
                flags_next = 0;
                Self::alu(state, &mut flags_next, 8, left, right, *size == 4);
                Self::commit(state, flags_next);
                Ok(next_ip)
            }
            I386Instruction::MovStore { rm, register, size } => {
                let address = Self::address_of(state, rm);
                let value = Self::get_rm(state, memory, register, 0, *size)?;
                Self::put_rm(state, memory, rm, address, *size, value)?;
                Ok(next_ip)
            }
            I386Instruction::MovLoad { rm, register, size } => {
                let address = Self::address_of(state, rm);
                let value = Self::get_rm(state, memory, rm, address, *size)?;
                Self::put_rm(state, memory, register, 0, *size, value)?;
                Ok(next_ip)
            }
            I386Instruction::Lea { rm, reg_word } => {
                let address = Self::address_of(state, rm);
                Self::set_word(state, *reg_word, address);
                Ok(next_ip)
            }
            I386Instruction::Nop => Ok(next_ip),
            I386Instruction::Cwde => {
                let value = Self::word(state, EAX_WORD) as i16 as i32 as u32;
                Self::set_word(state, EAX_WORD, value);
                Ok(next_ip)
            }
            I386Instruction::Cdq => {
                let value = if (Self::word(state, EAX_WORD) & 0x8000_0000) != 0 {
                    0xffff_ffff
                } else {
                    0
                };
                Self::set_word(state, EDX_WORD, value);
                Ok(next_ip)
            }
            I386Instruction::MoffsLoad { address, size } => {
                let value = Self::load(memory, *address, *size, 0)?;
                Self::put_rm(state, memory, &Rm::accumulator(), 0, *size, value)?;
                Ok(next_ip)
            }
            I386Instruction::MoffsStore { address, size } => {
                let value = Self::get_rm(state, memory, &Rm::accumulator(), 0, *size)?;
                Self::store(memory, *address, *size, 0, value)?;
                Ok(next_ip)
            }
            I386Instruction::StringOp { kind, wide, repeat } => {
                let size = if *wide { 4 } else { 1 } as u32;
                let mut count: u32 = 0;
                if *repeat {
                    count = Self::word(state, ECX_WORD);
                    if count == 0 {
                        return Ok(next_ip);
                    }
                }
                let step = if (state.flags.low_word() & 0x400) != 0 {
                    size.wrapping_neg()
                } else {
                    size
                };
                match kind {
                    0 => {
                        let source = Self::word(state, ESI_WORD);
                        let destination = Self::word(state, EDI_WORD);
                        let value = Self::load(memory, source, size as u8, 0)?;
                        Self::store(memory, destination, size as u8, 2, value)?;
                        Self::set_word(state, ESI_WORD, source.wrapping_add(step));
                        Self::set_word(state, EDI_WORD, destination.wrapping_add(step));
                    }
                    1 => {
                        let destination = Self::word(state, EDI_WORD);
                        let eax = Self::word(state, EAX_WORD);
                        let value = if *wide { eax } else { eax & 0xff };
                        Self::store(memory, destination, size as u8, 2, value)?;
                        Self::set_word(state, EDI_WORD, destination.wrapping_add(step));
                    }
                    _ => {
                        let source = Self::word(state, ESI_WORD);
                        let value = Self::load(memory, source, size as u8, 0)?;
                        let next_eax = if *wide {
                            value
                        } else {
                            (Self::word(state, EAX_WORD) & !0xff) | value
                        };
                        Self::set_word(state, EAX_WORD, next_eax);
                        Self::set_word(state, ESI_WORD, source.wrapping_add(step));
                    }
                }
                if !*repeat {
                    return Ok(next_ip);
                }
                Self::set_word(state, ECX_WORD, count.wrapping_sub(1));
                Ok(if count != 1 {
                    state.instruction_pointer as u32
                } else {
                    next_ip
                })
            }
            I386Instruction::TestAcc { size, immediate } => {
                flags_next = 0;
                Self::alu(
                    state,
                    &mut flags_next,
                    8,
                    Self::word(state, EAX_WORD),
                    *immediate,
                    *size == 4,
                );
                Self::commit(state, flags_next);
                Ok(next_ip)
            }
            I386Instruction::Shift {
                operation,
                rm,
                size,
                count_kind,
                count,
            } => {
                let register_count: u32 = Self::word(state, ECX_WORD) & 0xff;
                let effective = match count_kind {
                    0 => *count as u32,
                    1 => 1,
                    _ => register_count,
                };
                let address = Self::address_of(state, rm);
                let value = Self::get_rm(state, memory, rm, address, *size)?;
                if rm.ea.is_some() {
                    Self::probe_write(memory, address, *size, rm.seg)?;
                }
                let bits = if *size == 4 { 32 } else { 8 };
                let result = bridge_shift(state, *operation, bits, value as u64, effective);
                Self::put_rm(state, memory, rm, address, *size, result as u32)?;
                Ok(next_ip)
            }
            I386Instruction::Ret { adjustment } => {
                let target = Self::pop(state, memory)?;
                let esp = Self::word(state, ESP_WORD).wrapping_add(*adjustment);
                Self::set_word(state, ESP_WORD, esp);
                Ok(target)
            }
            I386Instruction::MovImm { rm, size, value } => {
                let address = Self::address_of(state, rm);
                Self::put_rm(state, memory, rm, address, *size, *value)?;
                Ok(next_ip)
            }
            I386Instruction::Leave => {
                let frame = Self::word(state, EBP_WORD);
                let value = Self::load(memory, frame, 4, 1)?;
                Self::set_word(state, ESP_WORD, frame.wrapping_add(4));
                Self::set_word(state, EBP_WORD, value);
                Ok(next_ip)
            }
            I386Instruction::Call { target } => {
                Self::push(state, memory, next_ip)?;
                Ok(*target)
            }
            I386Instruction::Jmp { target } | I386Instruction::JmpShort { target } => Ok(*target),
            I386Instruction::Cmc => {
                Self::commit(state, Self::value_flips_carry(state));
                Ok(next_ip)
            }
            I386Instruction::Clc => {
                state.flags.set(crate::guest_regs::GuestFlag::Carry, false);
                Ok(next_ip)
            }
            I386Instruction::Stc => {
                state.flags.set(crate::guest_regs::GuestFlag::Carry, true);
                Ok(next_ip)
            }
            I386Instruction::Cld => {
                state
                    .flags
                    .set(crate::guest_regs::GuestFlag::Direction, false);
                Ok(next_ip)
            }
            I386Instruction::Std => {
                state
                    .flags
                    .set(crate::guest_regs::GuestFlag::Direction, true);
                Ok(next_ip)
            }
            I386Instruction::GroupF6 {
                group,
                rm,
                size,
                immediate,
            } => {
                let address = Self::address_of(state, rm);
                match group {
                    0 => {
                        let left = Self::get_rm(state, memory, rm, address, *size)?;
                        flags_next = 0;
                        Self::alu(state, &mut flags_next, 8, left, *immediate, *size == 4);
                        Self::commit(state, flags_next);
                    }
                    1 => {
                        let value = Self::get_rm(state, memory, rm, address, *size)?;
                        let inverted = if *size == 4 { !value } else { !value & 0xff };
                        Self::put_rm(state, memory, rm, address, *size, inverted)?;
                    }
                    _ => {
                        let right = Self::get_rm(state, memory, rm, address, *size)?;
                        flags_next = 0;
                        let result = Self::alu(state, &mut flags_next, 5, 0, right, *size == 4);
                        Self::put_rm(state, memory, rm, address, *size, result)?;
                        Self::commit(state, flags_next);
                    }
                }
                Ok(next_ip)
            }
            I386Instruction::FfIncDec { decrement, rm } => {
                let address = Self::address_of(state, rm);
                let carry = state.flags.low_word() & 1;
                let value = Self::get_rm(state, memory, rm, address, 4)?;
                flags_next = 0;
                let result = Self::alu(
                    state,
                    &mut flags_next,
                    if *decrement { 5 } else { 0 },
                    value,
                    1,
                    true,
                );
                Self::put_rm(state, memory, rm, address, 4, result)?;
                flags_next = (flags_next & !1) | carry;
                Self::commit(state, flags_next);
                Ok(next_ip)
            }
            I386Instruction::FfCall { rm } => {
                let address = Self::address_of(state, rm);
                let target = Self::get_rm(state, memory, rm, address, 4)?;
                Self::push(state, memory, next_ip)?;
                Ok(target)
            }
            I386Instruction::FfJmp { rm } => {
                let address = Self::address_of(state, rm);
                let target = Self::get_rm(state, memory, rm, address, 4)?;
                Ok(target)
            }
            I386Instruction::FfPush { rm } => {
                let address = Self::address_of(state, rm);
                let value = Self::get_rm(state, memory, rm, address, 4)?;
                Self::push(state, memory, value)?;
                Ok(next_ip)
            }
            I386Instruction::Jcc32 { code, target } => {
                Ok(if Self::condition(state.flags.low_word(), *code) {
                    *target
                } else {
                    next_ip
                })
            }
            I386Instruction::SetCc { rm, code } => {
                let address = Self::address_of(state, rm);
                let value = if Self::condition(state.flags.low_word(), *code) {
                    1
                } else {
                    0
                };
                Self::put_rm(state, memory, rm, address, 1, value)?;
                Ok(next_ip)
            }
            I386Instruction::Cmov { rm, reg_word, code } => {
                let address = Self::address_of(state, rm);
                let value = Self::get_rm(state, memory, rm, address, 4)?;
                if Self::condition(state.flags.low_word(), *code) {
                    Self::set_word(state, *reg_word, value);
                }
                Ok(next_ip)
            }
            I386Instruction::MovZxSx {
                rm,
                reg_word,
                source_size,
                signed,
            } => {
                let address = Self::address_of(state, rm);
                let value = Self::get_rm(state, memory, rm, address, *source_size)?;
                let extended = if *signed {
                    if *source_size == 1 {
                        (value as u8 as i8) as i32 as u32
                    } else {
                        (value as u16 as i16) as i32 as u32
                    }
                } else {
                    value
                };
                Self::set_word(state, *reg_word, extended);
                Ok(next_ip)
            }
            I386Instruction::ImulReg { rm, reg_word } => {
                let address = Self::address_of(state, rm);
                let right = Self::get_rm(state, memory, rm, address, 4)?;
                let left = Self::word(state, *reg_word);
                let result = bridge_imul(state, 32, left as u64, right as u64);
                Self::set_word(state, *reg_word, result as u32);
                Ok(next_ip)
            }
            I386Instruction::Floating { opcode, parsed, ip } => {
                Self::execute_floating(*opcode, parsed, *ip, state, memory, numeric, next_ip)
            }
        }
    }

    fn value_flips_carry(state: &ProcessorState) -> u32 {
        state.flags.low_word() ^ 1
    }

    fn modrm_byte(parsed: &ParsedModrm) -> u8 {
        (parsed.mode << 6) | (parsed.reg << 3) | parsed.rm
    }

    fn execute_floating(
        opcode: u8,
        parsed: &ParsedModrm,
        ip: u32,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        numeric: &dyn NumericTransport,
        next_ip: u32,
    ) -> Result<u32, FastError> {
        let instruction = if parsed.mode == 3 {
            NumericInstruction {
                opcode,
                secondary_opcode: None,
                modrm: Some(Self::modrm_byte(parsed)),
                register_index: parsed.reg,
                operand: Some(NumericOperand::Register(parsed.rm)),
                prefix: 0,
                operand_bits: 32,
                immediate: None,
            }
        } else {
            // Memory operand: evaluate the effective address now (TS
            // `guestAddress(memory, BigInt(ea()), "read", 1)` wrap).
            let address = Self::ea_of(state, parsed.ea.as_ref().expect("memory mode has ea"));
            let address = Self::guest_address(crate::x87::Access::Read, address as u64, 1)?;
            NumericInstruction {
                opcode,
                secondary_opcode: None,
                modrm: Some(Self::modrm_byte(parsed)),
                register_index: parsed.reg,
                operand: Some(NumericOperand::Memory(address)),
                prefix: 0,
                operand_bits: 32,
                immediate: None,
            }
        };
        let saved = state.registers.checkpoint();
        let (low, high) = (state.flags.low_word(), state.flags.high_word());
        state.instruction_pointer = ip as u64;
        match numeric.execute_numeric(state, memory, &instruction) {
            Ok(NumericOutcome::Executed) => Ok(next_ip),
            Ok(NumericOutcome::Unsupported(detail)) => {
                let _ = state.registers.restore(&saved);
                state.flags.restore_words(low, high);
                Err(FastError::Unsupported(detail))
            }
            Ok(NumericOutcome::Exception { vector, detail }) => {
                let _ = state.registers.restore(&saved);
                state.flags.restore_words(low, high);
                Err(FastError::Fault { vector, detail })
            }
            Err(error) => {
                let _ = state.registers.restore(&saved);
                state.flags.restore_words(low, high);
                Err(FastError::Numeric(error))
            }
        }
    }

    fn decode_extended(cursor: &mut Cursor, op: u8, next: u32) -> Option<I386Instruction> {
        if (0x80..=0x8f).contains(&op) {
            let target = next.wrapping_add(cursor.u32());
            return Some(I386Instruction::Jcc32 {
                code: op & 15,
                target,
            });
        }
        if (0x90..=0x9f).contains(&op) {
            let decoded = Self::modrm(cursor.bytes, cursor.position, false)?;
            cursor.position = decoded.parsed.end;
            return Some(I386Instruction::SetCc {
                rm: decoded.rm,
                code: op & 15,
            });
        }
        if (0x40..=0x4f).contains(&op) {
            let decoded = Self::modrm(cursor.bytes, cursor.position, true)?;
            cursor.position = decoded.parsed.end;
            return Some(I386Instruction::Cmov {
                rm: decoded.rm,
                reg_word: decoded.parsed.reg as usize * 2,
                code: op & 15,
            });
        }
        match op {
            0xb6 | 0xb7 | 0xbe | 0xbf => {
                let source_size = if (op & 1) == 0 { 1 } else { 2 };
                let decoded = Self::modrm(cursor.bytes, cursor.position, source_size == 2)?;
                cursor.position = decoded.parsed.end;
                Some(I386Instruction::MovZxSx {
                    rm: decoded.rm,
                    reg_word: decoded.parsed.reg as usize * 2,
                    source_size,
                    signed: op >= 0xbe,
                })
            }
            0xaf => {
                let decoded = Self::modrm(cursor.bytes, cursor.position, true)?;
                cursor.position = decoded.parsed.end;
                Some(I386Instruction::ImulReg {
                    rm: decoded.rm,
                    reg_word: decoded.parsed.reg as usize * 2,
                })
            }
            _ => None,
        }
    }

    /// Condition codes (the TS `#condition` switch): computed on lowWord.
    fn condition(flags_low: u32, code: u8) -> bool {
        let carry = (flags_low & 1) != 0;
        let zero = (flags_low & 0x40) != 0;
        let sign = (flags_low & 0x80) != 0;
        let overflow = (flags_low & 0x800) != 0;
        match code & 15 {
            0 => overflow,
            1 => !overflow,
            2 => carry,
            3 => !carry,
            4 => zero,
            5 => !zero,
            6 => carry || zero,
            7 => !carry && !zero,
            8 => sign,
            9 => !sign,
            10 => (flags_low & 4) != 0,
            11 => (flags_low & 4) == 0,
            12 => sign != overflow,
            13 => sign == overflow,
            14 => zero || sign != overflow,
            _ => !zero && sign == overflow,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guest_regs::{create_guest_processor_state, Architecture, ProcessorInitialState};
    use crate::x87::X87Error;

    // Golden corpus: tables generated from the TypeScript oracle (`guest/x86/fast.ts`).
    include!("x86_fast_goldens.rs");

    /// Flat guest memory mapped at `MEM_BASE`.
    struct FlatMemory {
        base: u64,
        data: Vec<u8>,
    }

    impl FlatMemory {
        fn new(mem: &[u8]) -> Self {
            Self {
                base: 0x400000,
                data: mem.to_vec(),
            }
        }

        fn offset(
            &self,
            access: crate::x87::Access,
            address: u64,
            length: usize,
        ) -> Result<usize, X87Error> {
            if address < self.base {
                return Err(X87Error::MemoryFault(
                    crate::x87::MemoryFaultInfo::unmapped(access, address, length as u64),
                ));
            }
            let start = (address - self.base) as usize;
            if start
                .checked_add(length)
                .is_none_or(|end| end > self.data.len())
            {
                return Err(X87Error::MemoryFault(
                    crate::x87::MemoryFaultInfo::unmapped(access, address, length as u64),
                ));
            }
            Ok(start)
        }
    }

    impl X87Memory for FlatMemory {
        fn copy(&self, address: u64, byte_length: usize) -> Result<Vec<u8>, X87Error> {
            let start = self.offset(crate::x87::Access::Read, address, byte_length)?;
            Ok(self.data[start..start + byte_length].to_vec())
        }

        fn copy_into(&self, address: u64, destination: &mut [u8]) -> Result<(), X87Error> {
            let start = self.offset(crate::x87::Access::Read, address, destination.len())?;
            destination.copy_from_slice(&self.data[start..start + destination.len()]);
            Ok(())
        }

        fn write(&mut self, address: u64, bytes: &[u8]) -> Result<(), X87Error> {
            let start = self.offset(crate::x87::Access::Write, address, bytes.len())?;
            self.data[start..start + bytes.len()].copy_from_slice(bytes);
            Ok(())
        }
    }

    struct RecordingNumeric {
        log: std::cell::RefCell<Vec<(u8, u8, u8, u64)>>,
    }

    impl NumericTransport for RecordingNumeric {
        fn execute_numeric(
            &self,
            _state: &mut ProcessorState,
            _memory: &mut dyn X87Memory,
            instruction: &NumericInstruction,
        ) -> Result<NumericOutcome, X87Error> {
            let entry = match instruction.operand {
                Some(NumericOperand::Register(index)) => (
                    instruction.opcode,
                    instruction.register_index,
                    0u8,
                    index as u64,
                ),
                Some(NumericOperand::Memory(address)) => (
                    instruction.opcode,
                    instruction.register_index,
                    1u8,
                    address.saturating_sub(0x400000),
                ),
                None => (0u8, 0u8, 2u8, 0u64),
            };
            self.log.borrow_mut().push(entry);
            Ok(NumericOutcome::Executed)
        }
    }

    #[test]
    fn fast_cases_match_oracle() {
        for (index, case) in FAST_CASES.iter().enumerate() {
            let mut state = create_guest_processor_state(ProcessorInitialState {
                architecture: Architecture::I386,
                instruction_pointer: case.ip as u64,
                stack_pointer: 0x90000,
                flags: case.flags_value as u64,
                x87_control_word: 0x37f,
                mxcsr: 0x1f80,
                mxcsr_mask: 0xffff,
            })
            .expect("initial state");
            for (i, value) in case.initial_words.iter().enumerate() {
                state.registers.set_word(i, *value);
            }
            let mut memory = FlatMemory::new(case.mem_bytes);
            let numeric = RecordingNumeric {
                log: std::cell::RefCell::new(Vec::new()),
            };
            let fast = I386Fast::new();
            let next_ip = case.ip.wrapping_add(case.bytes.len() as u32);
            let built = fast.build(case.bytes, case.ip);
            match (case.outcome, built) {
                (1, None) => {
                    assert!(
                        numeric.log.borrow().is_empty(),
                        "case {index} numeric log on null build"
                    );
                    continue;
                }
                (1, Some(_)) => {
                    panic!("case {index}: oracle says null, build produced an instruction")
                }
                (_, None) => panic!("case {index}: oracle produced a step, build returned null"),
                (_, Some(instruction)) => {
                    let result =
                        fast.execute(&instruction, &mut state, &mut memory, &numeric, next_ip);
                    match case.outcome {
                        0 => {
                            let actual = result.unwrap_or_else(|err| {
                                panic!("case {index} should execute: {err:?}")
                            });
                            assert_eq!(actual, case.next_ip, "case {index} next ip");
                        }
                        2 => {
                            assert!(result.is_err(), "case {index} should fault");
                            assert!(
                                matches!(result.unwrap_err(), FastError::Memory(_)),
                                "case {index} memory fault kind"
                            );
                        }
                        _ => unreachable!(),
                    }
                }
            }
            assert_eq!(
                state.registers.checkpoint(),
                case.final_registers,
                "case {index} registers"
            );
            assert_eq!(
                state.flags.low_word(),
                case.final_low,
                "case {index} flags low"
            );
            assert_eq!(
                state.flags.high_word(),
                case.final_high,
                "case {index} flags high"
            );
            let digest = quake_foundation::sha256(&memory.data);
            assert_eq!(&digest, case.final_mem_sha, "case {index} memory sha");
            assert_eq!(
                state.instruction_pointer, case.state_ip,
                "case {index} state ip"
            );
            assert_eq!(
                numeric.log.borrow().as_slice(),
                case.numeric_log,
                "case {index} numeric log"
            );
        }
    }
}
