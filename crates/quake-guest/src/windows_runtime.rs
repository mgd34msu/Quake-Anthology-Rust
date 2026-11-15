// SPDX-License-Identifier: GPL-2.0-or-later
//! Windows guest runtime host.
//! Port of `src/guest/runtime/windows/runtime.ts`
//! (`WindowsGuestRuntime` heap/reservation subset).

use std::collections::{HashMap, HashSet};

/// Address.
pub type GuestAddress = u64;

/// `WindowsGuestRuntime` heap subset.
#[derive(Clone, Debug, Default)]
pub struct WindowsGuestRuntime {
    heaps: HashSet<u64>,
    reservations: HashMap<u64, (GuestAddress, usize)>,
    tls_indices: HashSet<u32>,
    next_heap: u64,
}

impl WindowsGuestRuntime {
    pub fn new() -> Self {
        Self {
            heaps: HashSet::new(),
            reservations: HashMap::new(),
            tls_indices: HashSet::new(),
            next_heap: 1,
        }
    }

    /// `allocate`: register a reservation.
    pub fn allocate(&mut self, address: GuestAddress, size: usize) -> Result<u64, String> {
        if size == 0 {
            return Err("Windows reservation size is required".to_string());
        }
        let heap = self.next_heap;
        self.next_heap += 1;
        self.heaps.insert(heap);
        self.reservations.insert(heap, (address, size));
        Ok(heap)
    }

    pub fn free(&mut self, heap: u64) -> Result<(), String> {
        if self.reservations.remove(&heap).is_none() {
            return Err("Windows reservation is unknown".to_string());
        }
        self.heaps.remove(&heap);
        Ok(())
    }

    pub fn allocation_size(&self, heap: u64) -> Option<usize> {
        self.reservations.get(&heap).map(|(_, size)| *size)
    }

    pub fn destroy_heap(&mut self, heap: u64) -> Result<(), String> {
        self.free(heap)
    }

    pub fn tls_alloc(&mut self, index: u32) -> Result<(), String> {
        if !self.tls_indices.insert(index) {
            return Err("Windows TLS index is already allocated".to_string());
        }
        Ok(())
    }
}



#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heaps_and_reservations() {
        let mut host = WindowsGuestRuntime::new();
        let heap = host.allocate(0x1000, 4096).unwrap();
        assert_eq!(host.allocation_size(heap), Some(4096));
        assert!(host.allocate(0x2000, 0).is_err());
        assert!(host.tls_alloc(1).is_ok());
        assert!(host.tls_alloc(1).is_err());
        assert!(host.free(heap).is_ok());
        assert!(host.free(heap).is_err());
    }
}
