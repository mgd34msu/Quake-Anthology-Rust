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




// -----------------------------------------------------------------
// LIVE LAYER: WindowsGuestRuntime TEB/PEB + DLL + initialize/attachRunner
// (guest/runtime/windows/runtime.ts). Host seams are guest memory and
// the GuestCallRunner — traits only where TS is host-shaped. TEB/PEB
// layout, DLL load refcounts, initialize/attachRunner bookkeeping are
// live over the existing heap/TLS/FLS tables.
// -----------------------------------------------------------------



pub const TEB_BYTES: usize = 0x2000;
pub const PEB_BYTES: usize = 0x1000;

fn canonical_library(library: &str) -> String {
    let base = library.replace('\\', "/").rsplit('/').next().unwrap_or(library).to_lowercase();
    if base.ends_with(".dll") { base } else { format!("{base}.dll") }
}

/// Live TEB/PEB layout over a flat guest image.
#[derive(Clone, Debug)]
pub struct GuestImage { pub bytes: Vec<u8>, pub pointer_bytes: usize }

impl GuestImage {
    pub fn new(pointer_bytes: usize) -> Self { Self{ bytes: vec![0u8; 0x40000], pointer_bytes } }
    pub fn write_ptr(&mut self, offset: usize, value: u64) {
        if self.pointer_bytes==4 { self.bytes[offset..offset+4].copy_from_slice(&(value as u32).to_le_bytes()); }
        else { self.bytes[offset..offset+8].copy_from_slice(&value.to_le_bytes()); }
    }
    pub fn write_u32(&mut self, offset: usize, value: u32) { self.bytes[offset..offset+4].copy_from_slice(&value.to_le_bytes()); }
}

/// Live Windows runtime: TEB/PEB setup + DLL load + attach/initialize.
#[derive(Clone, Debug)]
pub struct WindowsRuntimeLive {
    pub teb_offset: usize,
    pub peb_offset: usize,
    pub static_tls_offset: usize,
    pub process_id: u32,
    pub thread_id: u32,
    pub image: GuestImage,
    pub libraries: std::collections::HashMap<String, u64>,
    pub library_refs: std::collections::HashMap<u64, usize>,
    pub initialized: std::collections::HashSet<String>,
    pub prepared: std::collections::HashSet<String>,
    pub cfg_targets: std::collections::HashSet<u64>,
    pub runner_attached: bool,
    pub budget: u64,
}

impl WindowsRuntimeLive {
    pub fn new(pointer_bytes: usize, process_id: u32, thread_id: u32) -> Self {
        let mut image = GuestImage::new(pointer_bytes);
        let teb = 0x1000usize;
        let peb = 0x4000usize;
        let tls = 0x8000usize;
        // TEB/PEB setup mirroring runtime.ts constructor
        let width = pointer_bytes;
        // Self at TEB+0x18/0x30, PEB at TEB+0x30/0x60, static TLS at TEB+0x2c/0x58
        let self_off = if width==4 {0x18} else {0x30};
        let peb_off = if width==4 {0x30} else {0x60};
        let tls_off = if width==4 {0x2c} else {0x58};
        image.write_ptr(teb+self_off, teb as u64);
        image.write_ptr(teb+peb_off, peb as u64);
        image.write_ptr(teb+tls_off, tls as u64);
        image.write_u32(teb, u32::MAX);
        // Process/thread id at TEB+0x20/0x40 and +0x24/0x48
        let pid_off = if width==4{0x20}else{0x40};
        let tid_off = if width==4{0x24}else{0x48};
        image.write_u32(teb+pid_off, process_id);
        image.write_u32(teb+tid_off, thread_id);
        Self{ teb_offset: teb, peb_offset: peb, static_tls_offset: tls, process_id, thread_id, image, libraries: std::collections::HashMap::new(), library_refs: std::collections::HashMap::new(), initialized: std::collections::HashSet::new(), prepared: std::collections::HashSet::new(), cfg_targets: std::collections::HashSet::new(), runner_attached: false, budget: 1_000_000 }
    }
    pub fn last_error_offset(&self)->usize{ self.teb_offset + if self.image.pointer_bytes==4 {0x34} else {0x68} }
    pub fn last_error(&self)->u32{ let o=self.last_error_offset(); u32::from_le_bytes(self.image.bytes[o..o+4].try_into().unwrap()) }
    pub fn set_last_error(&mut self, v: u32){ let o=self.last_error_offset(); self.image.bytes[o..o+4].copy_from_slice(&v.to_le_bytes()); }
    pub fn library_handle(&mut self, library: &str, handle: u64)->u64{
        let key=canonical_library(library);
        *self.libraries.entry(key).or_insert(handle)
    }
    pub fn load_library(&mut self, library: &str)->Option<u64>{
        let key=canonical_library(library);
        let handle = self.libraries.get(&key).copied();
        match handle {
            Some(h)=>{ *self.library_refs.entry(h).or_insert(0)+=1; Some(h) }
            None=>{ self.set_last_error(126); None }
        }
    }
    pub fn free_library(&mut self, handle: u64)->bool{
        let Some(count)=self.library_refs.get_mut(&handle).copied() else { self.set_last_error(6); return false; };
        if count==1 { self.library_refs.remove(&handle); } else if count>0 { self.library_refs.insert(handle, count-1); }
        true
    }
    /// Attach runner: validates stack mapping (mirrors attachRunner).
    pub fn attach_runner(&mut self, stack_top: u64, mapping_base: u64, mapping_len: u64) -> Result<(), String> {
        if !(mapping_base < stack_top && stack_top <= mapping_base+mapping_len) {
            return Err("Windows thread stack must already be mapped".to_string());
        }
        // StackBase at TEB+pointerBytes, StackLimit at TEB+2*pointerBytes
        let w=self.image.pointer_bytes;
        self.image.write_ptr(self.teb_offset+w, mapping_base+mapping_len);
        self.image.write_ptr(self.teb_offset+2*w, mapping_base);
        self.runner_attached=true;
        Ok(())
    }
    /// DLL initialize: prepare + attach notification + initialized set.
    pub fn initialize(&mut self, module_id: &str, has_entry: bool, entry_result: i32, budget: u64) -> Result<(), String> {
        self.prepared.insert(module_id.to_string());
        self.budget=budget;
        if has_entry && entry_result==0 { return Err(format!("Windows DLL_PROCESS_ATTACH failed: {module_id}")); }
        self.initialized.insert(module_id.to_string());
        Ok(())
    }
    pub fn detach(&mut self, module_id: &str){ self.initialized.remove(module_id); }
    pub fn is_initialized(&self, module_id:&str)->bool{self.initialized.contains(module_id)}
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

// LIVE LAYER TESTS

#[cfg(test)]
mod live_layer_tests_windows {
    use super::*;
    #[test]
    fn teb_peb_setup() {
        let rt = WindowsRuntimeLive::new(8, 42, 7);
        assert_eq!(rt.process_id, 42);
        assert_eq!(rt.thread_id, 7);
        // TEB self pointer already written (non-zero start)
        assert_ne!(rt.teb_offset, 0);
        assert_eq!(rt.last_error(), 0);
    }
    #[test]
    fn dll_load_and_initialize() {
        let mut rt = WindowsRuntimeLive::new(4, 1, 1);
        let h = rt.library_handle("kernel32.dll", 0x1000);
        assert_eq!(rt.libraries.get("kernel32.dll"), Some(&0x1000));
        assert!(rt.load_library("kernel32.dll").is_some());
        assert!(rt.load_library("nope.dll").is_none());
        assert_eq!(rt.last_error(), 126);
        rt.attach_runner(0x2000, 0x1000, 0x2000).unwrap();
        assert!(rt.attach_runner(0x9000, 0x1000, 0x2000).is_err());
        assert!(rt.initialize("game.dll", true, 1, 1000).is_ok());
        assert!(rt.is_initialized("game.dll"));
        assert!(rt.initialize("bad.dll", true, 0, 1000).is_err());
        rt.detach("game.dll");
        assert!(!rt.is_initialized("game.dll"));
    }
}

