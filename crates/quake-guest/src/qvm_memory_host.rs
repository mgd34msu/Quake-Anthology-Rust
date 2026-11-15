// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM memory host.
//! Port of `QvmMemory` LOAD/STORE host paths from
//! `src/compat/qvm/interpreter.ts` over `GuestMemory`.

use crate::memory::{GuestMemory, GuestRead, GuestWrite};

/// Load a dword through the guest memory host.
pub fn host_load(memory: &GuestMemory, address: u32) -> Result<i32, String> {
    match memory.read_i32(address) {
        GuestRead::Value(value) => Ok(value),
        GuestRead::Fault(error) => Err(error),
    }
}

/// Store a dword through the guest memory host.
pub fn host_store(memory: &mut GuestMemory, address: u32, value: i32) -> Result<(), String> {
    match memory.write_i32(address, value) {
        GuestWrite::Ok => Ok(()),
        GuestWrite::Fault(error) => Err(error),
    }
}

/// Byte load.
pub fn host_load_byte(memory: &GuestMemory, address: u32) -> Result<i32, String> {
    match memory.read_bytes(address, 1) {
        GuestRead::Value(value) => Ok(value & 0xFF),
        GuestRead::Fault(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_roundtrip() {
        let mut memory = GuestMemory::new(1024);
        host_store(&mut memory, 0, 42).unwrap();
        assert_eq!(host_load(&memory, 0).unwrap(), 42);
        assert_eq!(host_load_byte(&memory, 0).unwrap(), 42);
        assert!(host_load(&memory, 99999).is_err());
        assert!(host_store(&mut memory, 99999, 1).is_err());
    }
}
