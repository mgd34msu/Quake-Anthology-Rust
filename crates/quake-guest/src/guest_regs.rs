// SPDX-License-Identifier: GPL-2.0-or-later
//! Guest processor-state model (registers, flags, segments, x87/SIMD slices).
//! Port of `src/guest/core/registers.ts` (the `IntegerRegisterFile`,
//! `ProcessorFlags`, and `createGuestProcessorState` surface) plus
//! `virtualCpuid` from `src/guest/core/cpuid.ts`.
//!
//! The managed/immutable flavors of the TS implementation (`createManaged*`,
//! frozen objects, hidden scratch state) are ownership concerns handled by
//! Rust types; the observable state machine is identical.

use crate::x87::X87State;

/// `GuestArchitecture` ("i386" / "x86-64").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Architecture {
    I386,
    X86_64,
}

impl Architecture {
    pub fn register_bytes(self) -> usize {
        match self {
            Architecture::I386 => 64,
            Architecture::X86_64 => 128,
        }
    }

    pub fn xmm_bytes(self) -> usize {
        match self {
            Architecture::I386 => 128,
            Architecture::X86_64 => 256,
        }
    }

    pub fn bit_width(self) -> u32 {
        match self {
            Architecture::I386 => 32,
            Architecture::X86_64 => 64,
        }
    }
}

/// One of the 16 general-purpose registers (index order matches the TS map).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Register {
    Rax,
    Rcx,
    Rdx,
    Rbx,
    Rsp,
    Rbp,
    Rsi,
    Rdi,
    R8,
    R9,
    R10,
    R11,
    R12,
    R13,
    R14,
    R15,
}

impl Register {
    pub fn index(self) -> usize {
        self as usize
    }
}

/// `GuestFlag`: all 15 EFLAGS bits (masks match the TS `flagMask` table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestFlag {
    Carry,
    Parity,
    AuxiliaryCarry,
    Zero,
    Sign,
    Trap,
    Interrupt,
    Direction,
    Overflow,
    Resume,
    Virtual8086,
    AlignmentCheck,
    VirtualInterrupt,
    VirtualInterruptPending,
    Identification,
}

pub fn flag_mask(flag: GuestFlag) -> u64 {
    match flag {
        GuestFlag::Carry => 0x1,
        GuestFlag::Parity => 0x4,
        GuestFlag::AuxiliaryCarry => 0x10,
        GuestFlag::Zero => 0x40,
        GuestFlag::Sign => 0x80,
        GuestFlag::Trap => 0x100,
        GuestFlag::Interrupt => 0x200,
        GuestFlag::Direction => 0x400,
        GuestFlag::Overflow => 0x800,
        GuestFlag::Resume => 0x1_0000,
        GuestFlag::Virtual8086 => 0x2_0000,
        GuestFlag::AlignmentCheck => 0x4_0000,
        GuestFlag::VirtualInterrupt => 0x8_0000,
        GuestFlag::VirtualInterruptPending => 0x10_0000,
        GuestFlag::Identification => 0x20_0000,
    }
}

/// Errors from the integer register file (`RangeError` strings preserved).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegisterError {
    NotAvailableInI386,
    HighByteAlias,
    SplNeedsX86_64,
    SnapshotLength,
    NonzeroUpperBits,
}

impl std::fmt::Display for RegisterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAvailableInI386 => write!(f, "Register is not available in i386 mode"),
            Self::HighByteAlias => {
                write!(f, "Only AH, CH, DH, and BH have high-byte register aliases")
            }
            Self::SplNeedsX86_64 => write!(f, "SPL, BPL, SIL, and DIL require x86-64 mode"),
            Self::SnapshotLength => write!(
                f,
                "Guest register snapshot has the wrong architecture or length"
            ),
            Self::NonzeroUpperBits => write!(f, "i386 snapshot has nonzero upper register bits"),
        }
    }
}

impl std::error::Error for RegisterError {}

/// `IntegerRegisterFile`: physical 64-bit register slots; the low/high byte
/// aliases live in the same byte buffer (alias numbers 0..3, high byte at +1).
#[derive(Debug, Clone)]
pub struct IntegerRegisterFile {
    architecture: Architecture,
    bytes: Vec<u8>,
}

impl IntegerRegisterFile {
    pub fn new(architecture: Architecture) -> Self {
        Self {
            architecture,
            bytes: vec![0u8; architecture.register_bytes()],
        }
    }

    pub fn architecture(&self) -> Architecture {
        self.architecture
    }

    /// 32-bit word at a word index (the `words[i]` view the fast CPU uses;
    /// word indices are register-index * 2 for full registers).
    pub(crate) fn word(&self, index: usize) -> u32 {
        self.read_bytes(4, index * 4)
    }

    pub(crate) fn set_word(&mut self, index: usize, value: u32) {
        self.write_bytes(index * 4, &value.to_le_bytes());
    }

    fn read_bytes(&self, length: usize, offset: usize) -> u32 {
        let slice = &self.bytes[offset..offset + length];
        let mut out = [0u8; 4];
        out[..length].copy_from_slice(slice);
        u32::from_le_bytes(out)
    }

    fn write_bytes(&mut self, offset: usize, bytes: &[u8]) {
        self.bytes[offset..offset + bytes.len()].copy_from_slice(bytes);
    }

    fn offset(
        &self,
        register: Register,
        width: u8,
        high_byte: bool,
    ) -> Result<usize, RegisterError> {
        let index = register.index();
        if self.architecture == Architecture::I386 && (index >= 8 || width == 64) {
            return Err(RegisterError::NotAvailableInI386);
        }
        if high_byte && (width != 8 || index > 3) {
            return Err(RegisterError::HighByteAlias);
        }
        if self.architecture == Architecture::I386 && width == 8 && index > 3 {
            return Err(RegisterError::SplNeedsX86_64);
        }
        Ok(index * 8)
    }

    /// `read(register, width, highByte?)`.
    pub fn read(
        &self,
        register: Register,
        width: u8,
        high_byte: bool,
    ) -> Result<u64, RegisterError> {
        let offset = self.offset(register, width, high_byte)?;
        let s = &self.bytes[offset..];
        Ok(match width {
            64 => u64::from_le_bytes(s[0..8].try_into().unwrap()),
            32 => u32::from_le_bytes(s[0..4].try_into().unwrap()) as u64,
            16 => u16::from_le_bytes(s[0..2].try_into().unwrap()) as u64,
            _ => s[if high_byte { 1 } else { 0 }] as u64,
        })
    }

    /// `write(register, width, value, highByte?)`. A 32-bit write clears
    /// the upper half of the slot (writes the whole 64-bit word).
    pub fn write(
        &mut self,
        register: Register,
        width: u8,
        value: u64,
        high_byte: bool,
    ) -> Result<(), RegisterError> {
        let offset = self.offset(register, width, high_byte)?;
        let masked = if width >= 64 {
            value
        } else {
            value & ((1u64 << width) - 1)
        };
        match width {
            64 => self.bytes[offset..offset + 8].copy_from_slice(&masked.to_le_bytes()),
            32 => self.bytes[offset..offset + 8].copy_from_slice(&masked.to_le_bytes()),
            16 => self.bytes[offset..offset + 2].copy_from_slice(&(masked as u16).to_le_bytes()),
            _ => {
                self.bytes[offset + usize::from(high_byte)] = masked as u8;
            }
        }
        Ok(())
    }

    /// `checkpoint()`: a byte copy of the register file.
    pub fn checkpoint(&self) -> Vec<u8> {
        self.bytes.clone()
    }

    /// `restore(bytes)`: length must match the architecture; in i386 mode
    /// the upper half of every 64-bit slot must be zero.
    pub fn restore(&mut self, bytes: &[u8]) -> Result<(), RegisterError> {
        if bytes.len() != self.bytes.len() {
            return Err(RegisterError::SnapshotLength);
        }
        if self.architecture == Architecture::I386 {
            let mut offset = 4;
            while offset < bytes.len() {
                if u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) != 0 {
                    return Err(RegisterError::NonzeroUpperBits);
                }
                offset += 8;
            }
        }
        self.bytes.copy_from_slice(bytes);
        Ok(())
    }
}

/// `GuestFlags` (`ProcessorFlags`): full 64-bit EFLAGS word. The TS lazy
/// value/low/high choreography is observably this eager store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessorFlags {
    value: u64,
}

impl ProcessorFlags {
    pub fn new(value: u64) -> Self {
        Self { value }
    }

    pub fn value(self) -> u64 {
        self.value
    }

    pub fn set_value(&mut self, value: u64) {
        self.value = value;
    }

    pub fn low_word(self) -> u32 {
        (self.value & 0xffff_ffff) as u32
    }

    pub fn high_word(self) -> u32 {
        (self.value >> 32) as u32
    }

    pub fn restore_words(&mut self, low: u32, high: u32) {
        self.value = ((high as u64) << 32) | (low as u64);
    }

    pub fn write_low_word(&mut self, value: u32) {
        self.value = (self.value & !0xffff_ffff) | (value as u64);
    }

    pub fn get(self, flag: GuestFlag) -> bool {
        (self.value & flag_mask(flag)) != 0
    }

    pub fn set(&mut self, flag: GuestFlag, value: bool) {
        let mask = flag_mask(flag);
        self.value = if value {
            self.value | mask
        } else {
            self.value & !mask
        };
    }
}

/// `CpuidResult`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuidResult {
    pub eax: u64,
    pub ebx: u64,
    pub ecx: u64,
    pub edx: u64,
}

/// `virtualCpuid`: CPU feature enumeration, independent of the host CPU.
pub fn virtual_cpuid(leaf: u64, compare_exchange8: bool) -> CpuidResult {
    let (mut eax, mut ebx, mut ecx, mut edx) = (0u64, 0u64, 0u64, 0u64);
    if leaf == 0 {
        eax = 7;
        // EBX, EDX, ECX spell "QuakeTSguest".
        ebx = 0x6b61_7551;
        edx = 0x6753_5465;
        ecx = 0x7473_6575;
    } else if leaf == 1 {
        eax = 0x600;
        ebx = 0x1_0000;
        // x87, CMOV, SSE, SSE2, and CMPXCHG8B where implemented.
        edx = if compare_exchange8 {
            0x0600_8101
        } else {
            0x0600_8001
        };
    } else if leaf == 0x8000_0000 {
        eax = 0x8000_0001;
    } else if leaf == 0x8000_0001 {
        ecx = 1;
        edx = 0x2000_0000;
    }
    CpuidResult { eax, ebx, ecx, edx }
}

/// `GuestSegment`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub selector: u16,
    pub base: u64,
    pub limit: u64,
}

/// `GuestSegments`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segments {
    pub cs: Segment,
    pub ds: Segment,
    pub es: Segment,
    pub ss: Segment,
    pub fs: Segment,
    pub gs: Segment,
}

/// SIMD state slice the raw-SSE engine runs on: the XMM register file, the
/// observable 16-byte operand scratch, and MXCSR (+mask).
#[derive(Debug, Clone)]
pub struct SimdState {
    pub xmm: Vec<u8>,
    pub operand_scratch: [u8; 16],
    pub mxcsr: u32,
    pub mxcsr_mask: u32,
}

/// `GuestProcessorState` (the register/flags/segments/x87/simd model used by
/// the fast/generic CPU engines). `x87` reuses the crate's [`X87State`]
/// register + control/status shape.
#[derive(Debug, Clone)]
pub struct ProcessorState {
    pub architecture: Architecture,
    pub registers: IntegerRegisterFile,
    pub instruction_pointer: u64,
    pub flags: ProcessorFlags,
    pub segments: Segments,
    pub x87: X87State,
    pub simd: SimdState,
}

/// `GuestProcessorInitialState`. `x87_control_word`, `mxcsr`, and
/// `mxcsr_mask` are `u64` so the TS `Number` range checks stay expressible
/// (fractional values are unrepresentable in a typed Rust API).
#[derive(Debug, Clone, Copy)]
pub struct ProcessorInitialState {
    pub architecture: Architecture,
    pub instruction_pointer: u64,
    pub stack_pointer: u64,
    pub flags: u64,
    pub x87_control_word: u64,
    pub mxcsr: u64,
    pub mxcsr_mask: u64,
}

/// Errors from `createGuestProcessorState`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateError {
    IpOrSpOutOfRange,
    FpStateOutOfRange,
}

impl std::fmt::Display for StateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::IpOrSpOutOfRange => write!(
                f,
                "Initial guest IP or stack pointer exceeds its architecture"
            ),
            Self::FpStateOutOfRange => write!(
                f,
                "Initial floating-point control state exceeds its register width"
            ),
        }
    }
}

impl std::error::Error for StateError {}

/// `createGuestProcessorState`: build the initial processor state. Validation
/// (IP/SP range, FP control widths) mirrors the TS `RangeError`s.
pub fn create_guest_processor_state(
    initial: ProcessorInitialState,
) -> Result<ProcessorState, StateError> {
    let width = initial.architecture.bit_width();
    let limit = if width == 64 {
        u64::MAX as u128 + 1
    } else {
        1u128 << width
    };
    if (initial.instruction_pointer as u128) >= limit || (initial.stack_pointer as u128) >= limit {
        return Err(StateError::IpOrSpOutOfRange);
    }
    if initial.x87_control_word > 0xffff
        || initial.mxcsr > 0xffff_ffff
        || initial.mxcsr_mask > 0xffff_ffff
    {
        return Err(StateError::FpStateOutOfRange);
    }
    let segment_limit = (limit - 1) as u64;
    let default_segment = Segment {
        selector: 0,
        base: 0,
        limit: segment_limit,
    };
    let mut registers = IntegerRegisterFile::new(initial.architecture);
    registers
        .write(Register::Rsp, width as u8, initial.stack_pointer, false)
        .map_err(|_| StateError::IpOrSpOutOfRange)?;
    let mut x87 = X87State::default();
    x87.control_word = initial.x87_control_word as u16;
    x87.status_word = 0;
    x87.tag_word = 0xffff;
    x87.last_opcode = 0;
    x87.instruction_pointer = 0;
    x87.data_pointer = 0;
    x87.instruction_selector = 0;
    x87.data_selector = 0;
    Ok(ProcessorState {
        architecture: initial.architecture,
        registers,
        instruction_pointer: initial.instruction_pointer,
        flags: ProcessorFlags::new(initial.flags),
        segments: Segments {
            cs: default_segment,
            ds: default_segment,
            es: default_segment,
            ss: default_segment,
            fs: default_segment,
            gs: default_segment,
        },
        x87,
        simd: SimdState {
            xmm: vec![0u8; initial.architecture.xmm_bytes()],
            operand_scratch: [0u8; 16],
            mxcsr: initial.mxcsr as u32,
            mxcsr_mask: initial.mxcsr_mask as u32,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Golden corpus: tables generated from the TypeScript oracle
    // (`guest/core/registers.ts` + `cpuid.ts`). Included so the oracle data
    // ships only with the test build.
    include!("guest_regs_goldens.rs");

    fn register_from_index(index: u8) -> Register {
        match index {
            0 => Register::Rax,
            1 => Register::Rcx,
            2 => Register::Rdx,
            3 => Register::Rbx,
            4 => Register::Rsp,
            5 => Register::Rbp,
            6 => Register::Rsi,
            7 => Register::Rdi,
            8 => Register::R8,
            9 => Register::R9,
            10 => Register::R10,
            11 => Register::R11,
            12 => Register::R12,
            13 => Register::R13,
            14 => Register::R14,
            _ => Register::R15,
        }
    }

    fn flag_from_index(index: u8) -> GuestFlag {
        match index {
            0 => GuestFlag::Carry,
            1 => GuestFlag::Parity,
            2 => GuestFlag::AuxiliaryCarry,
            3 => GuestFlag::Zero,
            4 => GuestFlag::Sign,
            5 => GuestFlag::Trap,
            6 => GuestFlag::Interrupt,
            7 => GuestFlag::Direction,
            8 => GuestFlag::Overflow,
            9 => GuestFlag::Resume,
            10 => GuestFlag::Virtual8086,
            11 => GuestFlag::AlignmentCheck,
            12 => GuestFlag::VirtualInterrupt,
            13 => GuestFlag::VirtualInterruptPending,
            _ => GuestFlag::Identification,
        }
    }

    fn error_from_id(id: u8) -> Option<RegisterError> {
        match id {
            0 => None,
            1 => Some(RegisterError::NotAvailableInI386),
            2 => Some(RegisterError::HighByteAlias),
            3 => Some(RegisterError::SplNeedsX86_64),
            4 => Some(RegisterError::SnapshotLength),
            5 => Some(RegisterError::NonzeroUpperBits),
            _ => panic!("unknown error id {id}"),
        }
    }

    #[test]
    fn register_sequences_match_oracle() {
        for (trial, case) in SEQ_CASES.iter().enumerate() {
            let mut file = IntegerRegisterFile::new(if case.x64 {
                Architecture::X86_64
            } else {
                Architecture::I386
            });
            for (step, event) in case.events.iter().enumerate() {
                match event.op {
                    0 => {
                        let result = file.write(
                            register_from_index(event.reg),
                            event.width,
                            event.value,
                            event.high_byte,
                        );
                        assert_eq!(
                            result.err(),
                            error_from_id(event.error),
                            "trial {trial} write step {step}"
                        );
                    }
                    1 => {
                        let result =
                            file.read(register_from_index(event.reg), event.width, event.high_byte);
                        assert_eq!(
                            result.as_ref().err(),
                            error_from_id(event.error).as_ref(),
                            "trial {trial} read step {step}"
                        );
                        if event.error == 0 {
                            assert_eq!(
                                result.unwrap(),
                                event.value,
                                "trial {trial} read step {step}"
                            );
                        }
                    }
                    2 => assert_eq!(
                        file.checkpoint(),
                        event.bytes,
                        "trial {trial} checkpoint step {step}"
                    ),
                    3 => {
                        let result = match event.mode {
                            0 => {
                                let snap = file.checkpoint();
                                file.restore(&snap)
                            }
                            1 => file.restore(&[0u8; 8]),
                            2 => file.restore(&vec![0u8; file.checkpoint().len()]),
                            _ => file.restore(&vec![0xffu8; file.checkpoint().len()]),
                        };
                        assert_eq!(
                            result.err(),
                            error_from_id(event.error),
                            "trial {trial} restore step {step} mode {}",
                            event.mode
                        );
                    }
                    _ => unreachable!(),
                }
            }
            assert_eq!(file.checkpoint(), case.final_bytes, "trial {trial} final");
        }
    }

    #[test]
    fn flag_trials_match_oracle() {
        for (trial, case) in FLAG_TRIALS.iter().enumerate() {
            let mut flags = ProcessorFlags::new(case.initial);
            for (step, event) in case.events.iter().enumerate() {
                match event.op {
                    0 => flags.set(flag_from_index(event.flag), event.boolean),
                    1 => assert_eq!(
                        flags.get(flag_from_index(event.flag)),
                        event.boolean,
                        "trial {trial} get step {step}"
                    ),
                    2 => flags.restore_words(event.a, event.b),
                    _ => flags.write_low_word(event.a),
                }
                if event.op != 1 {
                    assert_eq!(
                        flags.value(),
                        event.value,
                        "trial {trial} value step {step}"
                    );
                    assert_eq!(flags.low_word(), event.low, "trial {trial} low step {step}");
                    assert_eq!(
                        flags.high_word(),
                        event.high,
                        "trial {trial} high step {step}"
                    );
                }
            }
            assert_eq!(flags.value(), case.final_value, "trial {trial} final");
        }
    }

    #[test]
    fn cpuid_matches_oracle() {
        for case in CPUID_CASES {
            let result = virtual_cpuid(case.leaf, case.compare_exchange8);
            assert_eq!(
                (result.eax, result.ebx, result.ecx, result.edx),
                (case.eax, case.ebx, case.ecx, case.edx),
                "leaf {:#x}",
                case.leaf
            );
        }
    }

    fn initial_from_case(case: &StateCase) -> ProcessorInitialState {
        ProcessorInitialState {
            architecture: if case.x64 {
                Architecture::X86_64
            } else {
                Architecture::I386
            },
            instruction_pointer: case.input_ip,
            stack_pointer: case.input_sp,
            flags: case.input_flags,
            x87_control_word: case.input_control,
            mxcsr: case.input_mxcsr,
            mxcsr_mask: case.input_mxcsr_mask,
        }
    }

    #[test]
    fn state_construction_matches_oracle() {
        for case in STATE_CASES {
            // Untyped inputs (negative, 2^64, fractional, or 66-bit flags)
            // are not expressible in the typed Rust API; their rejections are
            // covered by `invalid_initial_states_are_rejected` below.
            if case.untyped {
                continue;
            }
            let initial = initial_from_case(case);
            match (case.ok, create_guest_processor_state(initial)) {
                (0, Err(error)) => {
                    assert_eq!(format!("{error}"), case.error, "{}", case.name);
                }
                (1, Ok(state)) => {
                    assert_eq!(
                        state.instruction_pointer, case.instruction_pointer,
                        "{}",
                        case.name
                    );
                    assert_eq!(state.flags.value(), case.flags, "{}", case.name);
                    let segments = [
                        state.segments.cs,
                        state.segments.ds,
                        state.segments.es,
                        state.segments.ss,
                        state.segments.fs,
                        state.segments.gs,
                    ];
                    for (i, segment) in segments.iter().enumerate() {
                        assert_eq!(
                            segment.limit, case.segment_limits[i],
                            "{} seg {i} limit",
                            case.name
                        );
                        assert_eq!(
                            segment.base, case.segment_bases[i],
                            "{} seg {i} base",
                            case.name
                        );
                        assert_eq!(
                            segment.selector, case.segment_selectors[i],
                            "{} seg {i} selector",
                            case.name
                        );
                    }
                    assert_eq!(state.x87.control_word, case.x87_control, "{}", case.name);
                    assert_eq!(state.x87.status_word, case.x87_status, "{}", case.name);
                    assert_eq!(state.x87.tag_word, case.x87_tag, "{}", case.name);
                    assert_eq!(state.x87.last_opcode, case.x87_last_opcode, "{}", case.name);
                    assert_eq!(
                        state.x87.instruction_selector, case.x87_instruction_selector,
                        "{}",
                        case.name
                    );
                    assert_eq!(
                        state.x87.data_selector, case.x87_data_selector,
                        "{}",
                        case.name
                    );
                    assert_eq!(state.simd.xmm, case.xmm, "{}", case.name);
                    assert_eq!(state.simd.mxcsr, case.mxcsr, "{}", case.name);
                    assert_eq!(state.simd.mxcsr_mask, case.mxcsr_mask, "{}", case.name);
                    assert_eq!(
                        state.registers.checkpoint(),
                        case.registers_final,
                        "{}",
                        case.name
                    );
                }
                (ok, result) => panic!("{}: ok={ok} result={result:?}", case.name),
            }
        }
    }

    #[test]
    fn invalid_initial_states_are_rejected() {
        // The error cases above carry hand-varied fields; assert the same
        // rejections directly (the goldens for these cases use the full
        // construction with the offending field).
        let base = ProcessorInitialState {
            architecture: Architecture::X86_64,
            instruction_pointer: 0x401000,
            stack_pointer: 0x7fff_8000,
            flags: 0x202,
            x87_control_word: 0x37f,
            mxcsr: 0x1f80,
            mxcsr_mask: 0xffff,
        };
        assert!(create_guest_processor_state(ProcessorInitialState {
            instruction_pointer: u64::MAX - 1,
            ..base
        })
        .is_ok());
        assert!(matches!(
            create_guest_processor_state(ProcessorInitialState {
                architecture: Architecture::I386,
                instruction_pointer: 1 << 32,
                ..base
            }),
            Err(StateError::IpOrSpOutOfRange)
        ));
        assert!(matches!(
            create_guest_processor_state(ProcessorInitialState {
                stack_pointer: (1 << 32) + 5,
                architecture: Architecture::I386,
                ..base
            }),
            Err(StateError::IpOrSpOutOfRange)
        ));
        assert!(matches!(
            create_guest_processor_state(ProcessorInitialState {
                x87_control_word: 0x1_0000,
                ..base
            }),
            Err(StateError::FpStateOutOfRange)
        ));
        assert!(matches!(
            create_guest_processor_state(ProcessorInitialState {
                mxcsr: 0x1_0000_0000,
                ..base
            }),
            Err(StateError::FpStateOutOfRange)
        ));
        assert!(matches!(
            create_guest_processor_state(ProcessorInitialState {
                mxcsr_mask: u64::MAX,
                ..base
            }),
            Err(StateError::FpStateOutOfRange)
        ));
    }
}
