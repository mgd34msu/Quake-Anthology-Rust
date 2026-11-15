// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM interpreter shell.
//! Port of `src/compat/qvm/interpreter.ts` (state subset).
//! Steps delegate to the real `qvm_exec` loop.

use crate::opcode::{parse_qvm_header, QvmProgramHeader};
use crate::qvm_exec::QvmExec;

/// QVM machine: header, budget, and a live exec image.
#[derive(Clone, Debug)]
pub struct QvmMachine {
    pub header: QvmProgramHeader,
    pub pc: usize,
    pub budget: u64,
    pub steps: u64,
    exec: QvmExec,
}

impl QvmMachine {
    pub fn load(bytes: &[u8], budget: u64) -> Result<Self, String> {
        Self::load_with_data(bytes, vec![0u8; 1 << 20], budget)
    }

    pub fn load_with_data(bytes: &[u8], data: Vec<u8>, budget: u64) -> Result<Self, String> {
        let _header = parse_qvm_header(bytes)?;
        let exec = QvmExec::load(bytes, data)?;
        let header = exec.header.clone();
        Ok(Self {
            header,
            pc: 0,
            budget,
            steps: 0,
            exec,
        })
    }

    /// Step one instruction via the real exec loop.
    pub fn step(&mut self) -> Result<(), String> {
        if self.steps >= self.budget {
            return Err("QVM instruction budget exceeded".to_string());
        }
        self.steps += 1;
        let halted = self.exec.step_once()?;
        self.pc = self.exec_pc();
        if halted {
            return Ok(());
        }
        Ok(())
    }

    fn exec_pc(&self) -> usize {
        self.exec.pc()
    }

    /// Stack words after stepping.
    pub fn stack(&self) -> &[i32] {
        self.exec.stack()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::opcode::QVM_HEADER_BYTES;

    fn fixture() -> Vec<u8> {
        let mut bytes = vec![0u8; QVM_HEADER_BYTES];
        bytes[0] = 0x0F;
        bytes
    }

    fn image(code: Vec<u8>) -> Vec<u8> {
        let mut full = vec![0u8; QVM_HEADER_BYTES];
        full[0] = 0x0F;
        full[8..12].copy_from_slice(&32u32.to_le_bytes());
        full[12..16].copy_from_slice(&(code.len() as u32).to_le_bytes());
        full.extend_from_slice(&code);
        full
    }

    #[test]
    fn load_and_budget() {
        let mut bytes = fixture();
        bytes[0] = 0x0F;
        let mut machine = QvmMachine::load(&bytes, 0).unwrap();
        assert!(machine.step().is_err());
        assert!(QvmMachine::load(&[], 10).is_err());
    }

    #[test]
    fn steps_execute() {
        let mut code = vec![8u8];
        code.extend_from_slice(&2i32.to_le_bytes());
        code.extend([2]);
        let mut machine = QvmMachine::load(&image(code), 10).unwrap();
        machine.step().unwrap();
        assert_eq!(machine.stack(), [2]);
    }
}
