// SPDX-License-Identifier: GPL-2.0-or-later
//! ABI processor snapshot.
//! Port of `captureAbiProcessorState` / `restoreAbiProcessorState`
//! in `guest/abi/runner.ts` (architecture + registers checkpoint +
//! instruction pointer/flags + x87 state; segments/simd stay with
//! the CPU state owners).

use crate::guest_regs::{Architecture, IntegerRegisterFile};
use crate::x87::X87State;

/// `AbiProcessorSnapshot` in `guest/abi/runner.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AbiProcessorSnapshot {
    pub architecture: String,
    pub registers: Vec<u8>,
    pub instruction_pointer: u64,
    pub flags: u64,
    pub x87: X87State,
}

/// `captureAbiProcessorState` in `guest/abi/runner.ts`.
pub fn capture_abi_processor_state(
    architecture: &str,
    registers: &IntegerRegisterFile,
    instruction_pointer: u64,
    flags: u64,
    x87: &X87State,
) -> AbiProcessorSnapshot {
    AbiProcessorSnapshot {
        architecture: architecture.to_owned(),
        registers: registers.checkpoint(),
        instruction_pointer,
        flags,
        x87: x87.clone(),
    }
}

/// `restoreAbiProcessorState` in `guest/abi/runner.ts`.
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
