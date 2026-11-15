// SPDX-License-Identifier: GPL-2.0-or-later
//! Windows guest runtime host.
//! Port of `src/guest/runtime/windows/runtime.ts`
//! (`WindowsGuestRuntime` heap / reservation / TLS / FLS / library
//! bookkeeping subset). The guest-memory-backed surfaces (TEB/PEB setup,
//! DLL loading, PE export resolution, CFG) stay on the Rust runner side;
//! this module owns the handle/index tables the services consult.

use std::collections::{HashMap, HashSet};

/// Address.
pub type GuestAddress = u64;

/// Fiber-local storage slot (`FlsAlloc` / `FlsGetValue` / `FlsSetValue` /
/// `FlsFree`): cleanup callback plus the stored pointer.
#[derive(Clone, Copy, Debug, Default)]
pub struct FiberSlot {
    pub callback: Option<GuestAddress>,
    pub value: Option<GuestAddress>,
}

/// `WindowsGuestRuntime` heap / TLS / FLS / library subset.
#[derive(Clone, Debug)]
pub struct WindowsGuestRuntime {
    heaps: HashSet<u64>,
    reservations: HashMap<u64, (GuestAddress, usize)>,
    tls_indices: HashSet<u32>,
    fiber_slots: HashMap<u32, FiberSlot>,
    libraries: HashMap<String, GuestAddress>,
    library_refs: HashMap<GuestAddress, usize>,
    next_heap: u64,
    last_error: u32,
}

impl WindowsGuestRuntime {
    pub fn new() -> Self {
        Self {
            heaps: HashSet::new(),
            reservations: HashMap::new(),
            tls_indices: HashSet::new(),
            fiber_slots: HashMap::new(),
            libraries: HashMap::new(),
            library_refs: HashMap::new(),
            next_heap: 1,
            last_error: 0,
        }
    }

    /// `lastError` (TEB `LastErrorValue` subset mirror).
    pub fn last_error(&self) -> u32 {
        self.last_error
    }

    /// `libraryHandle`: canonical name -> handle (insert on first bind).
    pub fn library_handle(&mut self, library: &str, handle: GuestAddress) -> GuestAddress {
        *self.libraries.entry(library.to_string()).or_insert(handle)
    }

    /// `libraryHandle` lookup (canonical name).
    pub fn lookup_library(&self, library: &str) -> Option<GuestAddress> {
        self.libraries.get(library).copied()
    }

    /// `loadLibrary`: bump the reference count.
    pub fn load_library(&mut self, handle: GuestAddress) -> usize {
        let count = self.library_refs.entry(handle).or_insert(0);
        *count += 1;
        *count
    }

    /// `freeLibrary`: drop a reference; `true` while still loaded.
    pub fn free_library(&mut self, handle: GuestAddress) -> bool {
        let Some(count) = self.library_refs.get_mut(&handle) else {
            return false;
        };
        if *count > 0 {
            *count -= 1;
        }
        *count > 0
    }

    /// `libraryReferences` snapshot.
    pub fn library_references(&self, handle: GuestAddress) -> usize {
        self.library_refs.get(&handle).copied().unwrap_or(0)
    }

    /// `TlsFree` / `TlsGetValue` gate.
    pub fn tls_has(&self, index: u32) -> bool {
        self.tls_indices.contains(&index)
    }

    /// `TlsFree`.
    pub fn tls_free(&mut self, index: u32) -> bool {
        self.tls_indices.remove(&index)
    }

    /// `FlsAlloc`: first free index in `0..128`.
    pub fn fls_alloc(&mut self, callback: Option<GuestAddress>) -> Result<u32, String> {
        for index in 0..128u32 {
            if !self.fiber_slots.contains_key(&index) {
                self.fiber_slots.insert(index, FiberSlot { callback, value: None });
                return Ok(index);
            }
        }
        self.last_error = 8;
        Err("Windows fiber slot table is full".to_string())
    }

    /// `FlsGetValue`.
    pub fn fls_get(&self, index: u32) -> Option<Option<GuestAddress>> {
        self.fiber_slots.get(&index).map(|slot| slot.value)
    }

    /// `FlsSetValue` (`true` on success).
    pub fn fls_set(&mut self, index: u32, value: Option<GuestAddress>) -> bool {
        if let Some(slot) = self.fiber_slots.get_mut(&index) {
            slot.value = value;
            true
        } else {
            false
        }
    }

    /// `FlsFree`: removes the slot and returns the cleanup pair for the
    /// caller to invoke (`None` when the index is unknown).
    pub fn fls_free(&mut self, index: u32) -> Option<FiberSlot> {
        self.fiber_slots.remove(&index)
    }

    /// `SetLastError`.
    pub fn set_last_error(&mut self, error: u32) {
        self.last_error = error;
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

impl Default for WindowsGuestRuntime {
    fn default() -> Self {
        Self::new()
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

    #[test]
    fn tls_fls_and_libraries() {
        let mut host = WindowsGuestRuntime::new();
        assert_eq!(host.last_error(), 0);
        host.set_last_error(87);
        assert_eq!(host.last_error(), 87);
        assert!(host.tls_has(3) == false);
        host.tls_alloc(3).unwrap();
        assert!(host.tls_has(3));
        assert!(host.tls_free(3));
        assert!(!host.tls_free(3));
        let handle = host.library_handle("kernel32.dll", 0x5000);
        assert_eq!(host.lookup_library("kernel32.dll"), Some(0x5000));
        assert_eq!(host.library_handle("kernel32.dll", 0x6000), 0x5000);
        assert_eq!(host.load_library(handle), 1);
        assert_eq!(host.load_library(handle), 2);
        assert!(host.free_library(handle));
        assert!(!host.free_library(handle));
        assert!(!host.free_library(handle));
        let index = host.fls_alloc(Some(0x7000)).unwrap();
        assert_eq!(index, 0);
        assert_eq!(host.fls_get(index), Some(None));
        assert!(host.fls_set(index, Some(0x2000)));
        assert_eq!(host.fls_get(index), Some(Some(0x2000)));
        let slot = host.fls_free(index).unwrap();
        assert_eq!((slot.callback, slot.value), (Some(0x7000), Some(0x2000)));
        assert!(host.fls_free(index).is_none());
        assert!(!host.fls_set(index, Some(1)));
    }
}
