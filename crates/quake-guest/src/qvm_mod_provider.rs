// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod provider.
//! Port of `src/compat/qvm/mod-provider.ts` (`QvmModProvider` subset).
//! Tick runs the artifact through the real `qvm_exec` loop.

use crate::opcode::{parse_qvm_header, QVM_HEADER_BYTES};
use crate::qvm_exec::QvmExec;

/// `QvmModProvider`.
#[derive(Clone, Debug)]
pub struct QvmModProvider {
    pub artifact_bytes: usize,
    exec: QvmExec,
    closed: bool,
}

impl QvmModProvider {
    /// `validateQvmMod` gate: artifact must hold a valid header.
    pub fn new(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < QVM_HEADER_BYTES {
            return Err("QVM artifact is truncated".to_string());
        }
        parse_qvm_header(bytes)?;
        let exec = QvmExec::load(bytes, vec![0u8; 1 << 20])?;
        Ok(Self {
            artifact_bytes: bytes.len(),
            exec,
            closed: false,
        })
    }

    pub fn closed(&self) -> bool {
        self.closed
    }

    pub fn close(&mut self) {
        self.closed = true;
    }

    /// Tick a guest call: run the exec image from pc 0 with a budget.
    pub fn tick(&mut self, entry: usize, budget: u64) -> Result<Vec<i32>, String> {
        if self.closed {
            return Err("QVM mod provider is closed".to_string());
        }
        self.exec.run(entry, budget)
    }

    pub fn stack(&self) -> &[i32] {
        self.exec.stack()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(code: Vec<u8>) -> Vec<u8> {
        let mut full = vec![0u8; QVM_HEADER_BYTES];
        full[0] = 0x0F;
        full[8..12].copy_from_slice(&32u32.to_le_bytes());
        full[12..16].copy_from_slice(&(code.len() as u32).to_le_bytes());
        full.extend_from_slice(&code);
        full
    }

    #[test]
    fn tick_executes() {
        let mut code = vec![8u8];
        code.extend_from_slice(&3i32.to_le_bytes());
        code.extend([2]);
        let mut provider = QvmModProvider::new(&image(code)).unwrap();
        assert!(!provider.closed());
        let out = provider.tick(0, 10).unwrap();
        assert_eq!(out, vec![3]);
        provider.close();
        assert!(provider.closed());
        assert!(provider.tick(0, 10).is_err());
        assert!(QvmModProvider::new(b"short").is_err());
    }
}
