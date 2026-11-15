// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM guest address translation.
//! Port of `src/compat/qvm/guest-memory.ts` (`QvmGuestMemory`):
//! host addresses refer to the same raw allocation read by QVM
//! LOAD/STORE.

use quake_contracts::execution::{GuestAddress, ModuleIdentity};

use crate::qvm_memory::QvmMemory;

/// Host address view over one QVM allocation.
pub struct QvmGuestMemory {
    module: ModuleIdentity,
    memory: QvmMemory,
}

impl QvmGuestMemory {
    pub fn new(module: ModuleIdentity, memory: QvmMemory) -> Self {
        Self { module, memory }
    }

    pub fn address_space(&self) -> String {
        format!("qvm-memory:{}", self.module)
    }

    fn address(&self, byte_offset: i64) -> Result<GuestAddress, String> {
        let length = self.memory.bytes().len() as i64;
        if byte_offset < 0 || byte_offset > length {
            return Err("QVM address exceeds allocation".to_string());
        }
        Ok(GuestAddress {
            address_space: self.address_space(),
            byte_offset,
        })
    }

    fn checked(&self, address: &GuestAddress, byte_length: usize) -> Result<usize, String> {
        if address.address_space != self.address_space() {
            return Err("QVM pointer belongs to another module instance".to_string());
        }
        let length = self.memory.bytes().len() as i64;
        if byte_length < 0
            || address.byte_offset < 0
            || address.byte_offset + byte_length as i64 > length
        {
            return Err("QVM address range exceeds allocation".to_string());
        }
        Ok(address.byte_offset as usize)
    }

    /// Raw pointer to host address; null pointers map to `None`.
    pub fn pointer(&self, raw_value: i64) -> Result<Option<GuestAddress>, String> {
        if raw_value < -0x8000_0000 || raw_value > 0xffff_ffff {
            return Err("QVM pointer is outside its 32-bit representation".to_string());
        }
        let word = raw_value as i32;
        match self.memory.pointer(word)? {
            None => Ok(None),
            Some(offset) => Ok(Some(self.address(offset as i64)?)),
        }
    }

    pub fn offset(&self, address: &GuestAddress, displacement: i64) -> Result<GuestAddress, String> {
        self.checked(address, 0)?;
        self.address(address.byte_offset + displacement)
    }

    /// Borrow a byte range as an owned copy.
    pub fn copy(&self, address: &GuestAddress, byte_length: usize) -> Result<Vec<u8>, String> {
        let start = self.checked(address, byte_length)?;
        Ok(self.memory.bytes()[start..start + byte_length].to_vec())
    }

    pub fn write(&mut self, address: &GuestAddress, bytes: &[u8]) -> Result<(), String> {
        let start = self.checked(address, bytes.len())?;
        self.memory.write_bytes(start, bytes)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guest() -> QvmGuestMemory {
        QvmGuestMemory::new(
            "q3:qagame".to_string(),
            QvmMemory::new(vec![0u8; 64]).unwrap(),
        )
    }

    #[test]
    fn translates_pointers() {
        let guest = guest();
        assert_eq!(guest.pointer(0).unwrap(), None);
        let address = guest.pointer(8).unwrap().unwrap();
        assert_eq!(address.byte_offset, 8);
        assert!(guest.pointer(0x1_0000_0000).is_err());
    }

    #[test]
    fn copies_and_writes_ranges() {
        let mut guest = guest();
        let address = guest.pointer(4).unwrap().unwrap();
        guest.write(&address, b"ab").unwrap();
        assert_eq!(guest.copy(&address, 2).unwrap(), b"ab");
        assert!(guest.copy(&address, 100).is_err());
    }

    #[test]
    fn rejects_foreign_addresses() {
        let guest = guest();
        let foreign = GuestAddress {
            address_space: "qvm-memory:other".to_string(),
            byte_offset: 0,
        };
        assert!(guest.copy(&foreign, 1).is_err());
    }
}
