// SPDX-License-Identifier: GPL-2.0-or-later
//! ABI processor snapshot.
//! Port of `captureAbiProcessorState` / `restoreAbiProcessorState`
//! in `guest/abi/runner.ts` (architecture + registers checkpoint +
//! instruction pointer/flags + segments + x87 state + SIMD lanes).
//! The SIMD scratch (`operand_scratch`) is views over the register
//! file and is not part of a snapshot, matching `GuestSimdState` in
//! `guest/core/contracts.ts`; only the XMM lanes and MXCSR pair are
//! captured.

use crate::guest_regs::{Architecture, IntegerRegisterFile, ProcessorState, Segment, Segments};
use crate::x87::X87State;

/// `GuestArchitecture` as a snapshot name (`i386` / `x86-64`).
pub fn architecture_name(architecture: Architecture) -> &'static str {
    match architecture {
        Architecture::I386 => "i386",
        Architecture::X86_64 => "x86-64",
    }
}

/// Snapshot name back to `GuestArchitecture` (None for unknown names).
pub fn architecture_from_name(name: &str) -> Option<Architecture> {
    match name {
        "i386" => Some(Architecture::I386),
        "x86-64" => Some(Architecture::X86_64),
        _ => None,
    }
}

/// Flat segment defaults for one architecture (`cs.base == 0` segments).
fn default_segments(architecture: Architecture) -> Segments {
    let limit = if architecture.bit_width() == 64 {
        u64::MAX
    } else {
        0xffff_ffff
    };
    let segment = Segment {
        selector: 0,
        base: 0,
        limit,
    };
    Segments {
        cs: segment,
        ds: segment,
        es: segment,
        ss: segment,
        fs: segment,
        gs: segment,
    }
}

/// `AbiProcessorSnapshot` in `guest/abi/runner.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AbiProcessorSnapshot {
    pub architecture: String,
    pub registers: Vec<u8>,
    pub instruction_pointer: u64,
    pub flags: u64,
    pub segments: Segments,
    pub x87: X87State,
    /// XMM register file bytes (`simd.xmm.slice()` in TS).
    pub simd_xmm: Vec<u8>,
    pub mxcsr: u32,
    pub mxcsr_mask: u32,
}

/// `captureAbiProcessorState` in `guest/abi/runner.ts` (legacy subset
/// entry point: captures only the carried slices; segments and SIMD
/// lanes default to the flat state of the carried architecture, so
/// restores through [`restore_processor_state`] still see a coherent
/// full snapshot).
pub fn capture_abi_processor_state(
    architecture: &str,
    registers: &IntegerRegisterFile,
    instruction_pointer: u64,
    flags: u64,
    x87: &X87State,
) -> AbiProcessorSnapshot {
    let arch = registers.architecture();
    AbiProcessorSnapshot {
        architecture: architecture.to_owned(),
        registers: registers.checkpoint(),
        instruction_pointer,
        flags,
        segments: default_segments(arch),
        x87: x87.clone(),
        simd_xmm: vec![0u8; arch.xmm_bytes()],
        mxcsr: 0,
        mxcsr_mask: 0,
    }
}

/// `captureAbiProcessorState` over the whole `GuestProcessorState`.
pub fn capture_processor_state(state: &ProcessorState) -> AbiProcessorSnapshot {
    AbiProcessorSnapshot {
        architecture: architecture_name(state.architecture).to_owned(),
        registers: state.registers.checkpoint(),
        instruction_pointer: state.instruction_pointer,
        flags: state.flags.value(),
        segments: state.segments,
        x87: state.x87.clone(),
        simd_xmm: state.simd.xmm.clone(),
        mxcsr: state.simd.mxcsr,
        mxcsr_mask: state.simd.mxcsr_mask,
    }
}

/// `restoreAbiProcessorState` in `guest/abi/runner.ts` (legacy subset
/// entry point: restores only the carried slices).
pub fn restore_abi_processor_state(
    architecture: &str,
    registers: &mut IntegerRegisterFile,
    instruction_pointer: &mut u64,
    flags: &mut u64,
    x87: &mut X87State,
    snapshot: &AbiProcessorSnapshot,
) -> Result<(), String> {
    if architecture != snapshot.architecture {
        return Err("ABI processor snapshot architecture differs".to_owned());
    }
    registers
        .restore(&snapshot.registers)
        .map_err(|error| error.to_string())?;
    *instruction_pointer = snapshot.instruction_pointer;
    *flags = snapshot.flags;
    *x87 = snapshot.x87.clone();
    Ok(())
}

/// `restoreAbiProcessorState` over the whole `GuestProcessorState`.
pub fn restore_processor_state(
    state: &mut ProcessorState,
    snapshot: &AbiProcessorSnapshot,
) -> Result<(), String> {
    if architecture_name(state.architecture) != snapshot.architecture {
        return Err("ABI processor snapshot architecture differs".to_owned());
    }
    state
        .registers
        .restore(&snapshot.registers)
        .map_err(|error| error.to_string())?;
    state.instruction_pointer = snapshot.instruction_pointer;
    state.flags.set_value(snapshot.flags);
    state.segments = snapshot.segments;
    state.x87 = snapshot.x87.clone();
    if snapshot.simd_xmm.len() != state.simd.xmm.len() {
        return Err("ABI processor snapshot SIMD width differs".to_owned());
    }
    state.simd.xmm.copy_from_slice(&snapshot.simd_xmm);
    state.simd.mxcsr = snapshot.mxcsr;
    state.simd.mxcsr_mask = snapshot.mxcsr_mask;
    Ok(())
}
