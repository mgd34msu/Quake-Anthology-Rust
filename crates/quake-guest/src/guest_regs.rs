// SPDX-License-Identifier: GPL-2.0-or-later
//! Guest processor-state model (registers, flags, segments, x87/SIMD slices).
//! Port of `src/guest/core/registers.ts` (the `IntegerRegisterFile`,
//! `ProcessorFlags`, `createGuestProcessorState`, and the managed-identity
//! `createManagedGuestProcessorState`/`managedGuestProcessor` surface) plus
//! `virtualCpuid` from `src/guest/core/cpuid.ts`.
//!
//! The managed/immutable flavors of the TS implementation (`createManaged*`,
//! frozen objects, hidden scratch state) are ownership concerns handled by
//! Rust types; the observable state machine is identical. Managed identity
//! (the TS `WeakMap` keyed by state object) is ported as an identity-keyed
//! registry over a per-state `u64` token, with [`ManagedProcessor`]
//! borrowing the live register/flag storage.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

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

    /// `attached()`: the register buffer is still sized for the architecture.
    /// The TS managed x64 path gates block execution on a detached bank; the
    /// owned `Vec` here cannot detach, so this is structurally always true,
    /// but kept for API parity with the TS surface.
    pub fn attached(&self) -> bool {
        self.bytes.len() == self.architecture.register_bytes()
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

    /// `checkpoint(destination?)`: copy the register file into a caller-owned
    /// buffer, reusing the snapshot-length `RangeError` on mismatch. The TS
    /// generic/managed CPU loops thread one scratch buffer through this form
    /// to avoid per-instruction allocation.
    pub fn checkpoint_into(&self, destination: &mut [u8]) -> Result<(), RegisterError> {
        if destination.len() != self.bytes.len() {
            return Err(RegisterError::SnapshotLength);
        }
        destination.copy_from_slice(&self.bytes);
        Ok(())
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
    /// Identity token for the managed registry (`None` for states built by
    /// [`create_guest_processor_state`], `Some(id)` for states built by
    /// [`create_managed_guest_processor_state`]). The token travels with the
    /// value, so moves keep the identity the TS `WeakMap` keys on.
    managed_id: Option<u64>,
}

/// Identity-keyed registry of managed states (`managedProcessors` WeakMap).
/// Each managed state inserts its token on creation; lookup borrows the
/// live `registers`/`flags` from the passed state so bytes stay aliased.
static NEXT_MANAGED_PROCESSOR_ID: AtomicU64 = AtomicU64::new(1);
static MANAGED_PROCESSORS: OnceLock<Mutex<HashSet<u64>>> = OnceLock::new();

fn managed_processors() -> &'static Mutex<HashSet<u64>> {
    MANAGED_PROCESSORS.get_or_init(|| Mutex::new(HashSet::new()))
}

/// `ManagedProcessor`: the live register/flag bindings of a managed state,
/// borrowed from the [`ProcessorState`] so reads observe the same bytes.
#[derive(Debug)]
pub struct ManagedProcessor<'a> {
    pub registers: &'a IntegerRegisterFile,
    pub flags: &'a ProcessorFlags,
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
    create_state(initial, false)
}

/// `createManagedGuestProcessorState`: same construction as
/// [`create_guest_processor_state`], additionally registered in the managed
/// identity registry so [`managed_guest_processor`] resolves it. The TS
/// stable architectural bindings (frozen `defineProperty` bindings) stay
/// ownership concerns in Rust; register/flag bytes remain live.
pub fn create_managed_guest_processor_state(
    initial: ProcessorInitialState,
) -> Result<ProcessorState, StateError> {
    create_state(initial, true)
}

fn create_state(
    initial: ProcessorInitialState,
    managed: bool,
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
    let x87 = X87State {
        control_word: initial.x87_control_word as u16,
        status_word: 0,
        tag_word: 0xffff,
        last_opcode: 0,
        instruction_pointer: 0,
        data_pointer: 0,
        instruction_selector: 0,
        data_selector: 0,
        ..Default::default()
    };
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
        managed_id: if managed {
            let id = NEXT_MANAGED_PROCESSOR_ID.fetch_add(1, Ordering::Relaxed);
            managed_processors()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .insert(id);
            Some(id)
        } else {
            None
        },
    })
}

/// `managedGuestProcessor`: `Some` ([`ManagedProcessor`]) for states built
/// by [`create_managed_guest_processor_state`], `None` otherwise. The view
/// borrows the state's own `registers`/`flags`, so it aliases the live
/// bytes the TS `WeakMap` entry shares.
pub fn managed_guest_processor(state: &ProcessorState) -> Option<ManagedProcessor<'_>> {
    let id = state.managed_id?;
    let registry = managed_processors()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if registry.contains(&id) {
        Some(ManagedProcessor {
            registers: &state.registers,
            flags: &state.flags,
        })
    } else {
        None
    }
}
