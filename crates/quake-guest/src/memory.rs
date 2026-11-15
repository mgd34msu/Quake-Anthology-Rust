// SPDX-License-Identifier: GPL-2.0-or-later
//! Bounded guest memory.
//! Port of the `src/guest/memory/` surface: every access is checked.

use crate::x87::{X87Error, X87Memory};

pub const VMMEM_BASE: u32 = 1 << 20;
pub const VMMAIN: u32 = 1;
/// Guest pointer width (`GuestPointerBytes`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestPointerBytes {
    Bytes2,
    Bytes4,
    Bytes8,
}

impl GuestPointerBytes {
    pub fn bytes(self) -> i128 {
        match self {
            GuestPointerBytes::Bytes2 => 2,
            GuestPointerBytes::Bytes4 => 4,
            GuestPointerBytes::Bytes8 => 8,
        }
    }
}

/// `wrapGuestPointer` (`BigInt.asUintN`).
pub fn wrap_guest_pointer(value: i128, pointer_bytes: GuestPointerBytes) -> i128 {
    let bits = pointer_bytes.bytes() * 8;
    value & ((1i128 << bits) - 1)
}

/// `signedGuestPointer` (`BigInt.asIntN`).
pub fn signed_guest_pointer(value: i128, pointer_bytes: GuestPointerBytes) -> i128 {
    let bits = pointer_bytes.bytes() * 8;
    let wrapped = wrap_guest_pointer(value, pointer_bytes);
    if (wrapped >> (bits - 1)) & 1 == 1 {
        wrapped - (1i128 << bits)
    } else {
        wrapped
    }
}

/// `addGuestPointer`.
pub fn add_guest_pointer(value: i128, displacement: i128, pointer_bytes: GuestPointerBytes) -> i128 {
    wrap_guest_pointer(value + displacement, pointer_bytes)
}


/// Guest read result.
#[derive(Debug, Clone)]
pub enum GuestRead {
    Value(i32),
    Fault(String),
}

/// Guest write result.
#[derive(Debug, Clone)]
pub enum GuestWrite {
    Ok,
    Fault(String),
}

/// Byte-addressed guest memory. All access is bounds-checked.
pub struct GuestMemory {
    bytes: Vec<u8>,
}

impl GuestMemory {
    pub fn new(size: usize) -> Self {
        Self {
            bytes: vec![0u8; size],
        }
    }

    pub fn size(&self) -> usize {
        self.bytes.len()
    }

    pub fn read_i32(&self, address: u32) -> GuestRead {
        if (address as usize) + 4 > self.bytes.len() {
            return GuestRead::Fault(format!("read at {} exceeds memory", address));
        }
        let o = address as usize;
        GuestRead::Value(i32::from_le_bytes([
            self.bytes[o],
            self.bytes[o + 1],
            self.bytes[o + 2],
            self.bytes[o + 3],
        ]))
    }

    pub fn write_i32(&mut self, address: u32, value: i32) -> GuestWrite {
        if (address as usize) + 4 > self.bytes.len() {
            return GuestWrite::Fault(format!("write at {} exceeds memory", address));
        }
        let o = address as usize;
        self.bytes[o..o + 4].copy_from_slice(&value.to_le_bytes());
        GuestWrite::Ok
    }

    pub fn read_bytes(&self, address: u32, len: usize) -> GuestRead {
        if (address as usize) + len > self.bytes.len() {
            return GuestRead::Fault(format!("read at {} exceeds memory", address));
        }
        let o = address as usize;
        let raw = &self.bytes[o..o + len];
        let value = raw.iter().fold(0i32, |acc, &b| (acc << 8) | b as i32);
        GuestRead::Value(value)
    }

    pub fn base(&self) -> u32 {
        VMMEM_BASE
    }

    /// Checked byte copy for the x87 memory surface.
    pub fn copy_bytes(&self, address: u64, byte_length: usize) -> Result<Vec<u8>, X87Error> {
        let start = address as usize;
        if start
            .checked_add(byte_length)
            .is_none_or(|end| end > self.bytes.len())
        {
            return Err(X87Error::MemoryFault(
                crate::x87::MemoryFaultInfo::unmapped(
                    crate::x87::Access::Read,
                    address,
                    byte_length as u64,
                ),
            ));
        }
        Ok(self.bytes[start..start + byte_length].to_vec())
    }

    /// Checked byte read into `destination`.
    pub fn copy_into_bytes(&self, address: u64, destination: &mut [u8]) -> Result<(), X87Error> {
        let start = address as usize;
        if start
            .checked_add(destination.len())
            .is_none_or(|end| end > self.bytes.len())
        {
            return Err(X87Error::MemoryFault(
                crate::x87::MemoryFaultInfo::unmapped(
                    crate::x87::Access::Read,
                    address,
                    destination.len() as u64,
                ),
            ));
        }
        destination.copy_from_slice(&self.bytes[start..start + destination.len()]);
        Ok(())
    }

    /// Checked byte write.
    pub fn write_bytes(&mut self, address: u64, bytes: &[u8]) -> Result<(), X87Error> {
        let start = address as usize;
        if start
            .checked_add(bytes.len())
            .is_none_or(|end| end > self.bytes.len())
        {
            return Err(X87Error::MemoryFault(
                crate::x87::MemoryFaultInfo::unmapped(
                    crate::x87::Access::Write,
                    address,
                    bytes.len() as u64,
                ),
            ));
        }
        self.bytes[start..start + bytes.len()].copy_from_slice(bytes);
        Ok(())
    }
}

impl X87Memory for GuestMemory {
    fn copy(&self, address: u64, byte_length: usize) -> Result<Vec<u8>, X87Error> {
        self.copy_bytes(address, byte_length)
    }

    fn copy_into(&self, address: u64, destination: &mut [u8]) -> Result<(), X87Error> {
        self.copy_into_bytes(address, destination)
    }

    fn write(&mut self, address: u64, bytes: &[u8]) -> Result<(), X87Error> {
        self.write_bytes(address, bytes)
    }
}

impl Default for GuestMemory {
    fn default() -> Self {
        Self::new(1024 * 1024)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_write_round_trips() {
        let mut memory = GuestMemory::new(64);
        assert!(matches!(memory.write_i32(0, 42), GuestWrite::Ok));
        assert!(matches!(memory.read_i32(0), GuestRead::Value(42)));
        assert!(matches!(memory.read_i32(100), GuestRead::Fault(_)));
    }

    #[test]
    fn byte_copy_round_trips() {
        let mut memory = GuestMemory::new(64);
        assert!(memory.write_bytes(4, &[1, 2, 3, 4]).is_ok());
        assert_eq!(memory.copy_bytes(4, 4).unwrap(), vec![1, 2, 3, 4]);
        let mut dst = [0u8; 3];
        assert!(memory.copy_into_bytes(5, &mut dst).is_ok());
        assert_eq!(dst, [2, 3, 4]);
        assert!(matches!(
            memory.copy_bytes(60, 10),
            Err(X87Error::MemoryFault(_))
        ));
        assert!(matches!(
            memory.write_bytes(63, &[9, 9]),
            Err(X87Error::MemoryFault(_))
        ));
        assert!(matches!(
            memory.copy_into_bytes(u64::MAX, &mut dst),
            Err(X87Error::MemoryFault(_))
        ));
    }

    #[test]
    fn pointer_widths() {
        assert_eq!(wrap_guest_pointer(0x1_0000, GuestPointerBytes::Bytes2), 0);
        assert_eq!(wrap_guest_pointer(-1, GuestPointerBytes::Bytes2), 0xFFFF);
        assert_eq!(signed_guest_pointer(0xFFFF, GuestPointerBytes::Bytes2), -1);
        assert_eq!(signed_guest_pointer(0x7FFF, GuestPointerBytes::Bytes2), 0x7FFF);
        assert_eq!(signed_guest_pointer(0x8000, GuestPointerBytes::Bytes2), -0x8000);
        assert_eq!(add_guest_pointer(0, -1, GuestPointerBytes::Bytes4), 0xFFFF_FFFF);
        assert_eq!(add_guest_pointer(0xFFFF_FFFF, 1, GuestPointerBytes::Bytes4), 0);
        assert_eq!(wrap_guest_pointer(-1, GuestPointerBytes::Bytes8), i64::MAX as i128 * 2 + 1);
    }
}
