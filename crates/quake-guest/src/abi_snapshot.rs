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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guest_regs::{create_guest_processor_state, ProcessorInitialState};

    fn processor(architecture: Architecture) -> ProcessorState {
        create_guest_processor_state(ProcessorInitialState {
            architecture,
            instruction_pointer: 0x1000,
            stack_pointer: 0x8000,
            flags: 0x202,
            x87_control_word: 0x37f,
            mxcsr: 0x1f80,
            mxcsr_mask: 0xffff,
        })
        .unwrap()
    }

    #[test]
    fn snapshot_roundtrip() {
        let registers = IntegerRegisterFile::new(Architecture::X86_64);
        let x87 = X87State::default();
        let snapshot = capture_abi_processor_state("x86-64", &registers, 0x1000, 0x202, &x87);
        let mut restored_registers = IntegerRegisterFile::new(Architecture::X86_64);
        let mut ip = 0;
        let mut flags = 0;
        let mut restored_x87 = X87State::default();
        restore_abi_processor_state(
            "x86-64",
            &mut restored_registers,
            &mut ip,
            &mut flags,
            &mut restored_x87,
            &snapshot,
        )
        .unwrap();
        assert_eq!(ip, 0x1000);
        assert_eq!(flags, 0x202);
        assert_eq!(restored_x87, x87);
        let wrong = restore_abi_processor_state(
            "x86",
            &mut restored_registers,
            &mut ip,
            &mut flags,
            &mut restored_x87,
            &snapshot,
        );
        assert!(wrong.is_err());
    }

    #[test]
    fn processor_state_roundtrip_covers_segments_and_simd() {
        let mut state = processor(Architecture::X86_64);
        state
            .registers
            .write(crate::guest_regs::Register::Rax, 64, 0xdead_beef, false)
            .unwrap();
        state.segments.fs.base = 0x1234_0000;
        state.simd.xmm[0] = 0xab;
        state.simd.mxcsr = 0x1f80;
        state.x87.status_word = 0x5a5a;
        let snapshot = capture_processor_state(&state);
        state
            .registers
            .write(crate::guest_regs::Register::Rax, 64, 0, false)
            .unwrap();
        state.segments.fs.base = 0;
        state.simd.xmm[0] = 0;
        state.x87.status_word = 0;
        restore_processor_state(&mut state, &snapshot).unwrap();
        assert_eq!(
            state
                .registers
                .read(crate::guest_regs::Register::Rax, 64, false)
                .unwrap(),
            0xdead_beef
        );
        assert_eq!(state.segments.fs.base, 0x1234_0000);
        assert_eq!(state.simd.xmm[0], 0xab);
        assert_eq!(state.x87.status_word, 0x5a5a);
        assert_eq!(state.instruction_pointer, 0x1000);
        assert_eq!(state.flags.value(), 0x202);
    }

    #[test]
    fn architecture_names_and_mismatch() {
        assert_eq!(architecture_name(Architecture::I386), "i386");
        assert_eq!(architecture_name(Architecture::X86_64), "x86-64");
        assert_eq!(architecture_from_name("i386"), Some(Architecture::I386));
        assert_eq!(architecture_from_name("x86-64"), Some(Architecture::X86_64));
        assert_eq!(architecture_from_name("arm64"), None);
        let mut state = processor(Architecture::I386);
        let snapshot = capture_processor_state(&state);
        let mut other = processor(Architecture::X86_64);
        assert!(restore_processor_state(&mut other, &snapshot).is_err());
        let _ = &mut state;
    }

    #[test]
    fn simd_width_mismatch_is_rejected() {
        let mut state = processor(Architecture::X86_64);
        let mut snapshot = capture_processor_state(&state);
        snapshot.simd_xmm.truncate(16);
        assert!(restore_processor_state(&mut state, &snapshot).is_err());
    }
}
