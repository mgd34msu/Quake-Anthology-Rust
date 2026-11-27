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
