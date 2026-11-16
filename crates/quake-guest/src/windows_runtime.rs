// SPDX-License-Identifier: GPL-2.0-or-later
//! Windows guest runtime host.
//! Port of `src/guest/runtime/windows/runtime.ts`
//! (`WindowsGuestRuntime` heap / reservation / TLS / FLS / library
//! bookkeeping subset). TEB/PEB setup, DLL loading, PE export
//! resolution, and control-flow-guard table handling drive the live
//! `WindowsRuntimeLive` layer over the handle/index tables.

use std::collections::{HashMap, HashSet};

use crate::exports::{ExportSymbol, ExportTarget, PeExport, PeImageExports, resolve_pe_export};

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
// + PE export resolution + CFG (guest/runtime/windows/runtime.ts).
// Host seams are guest memory and the GuestCallRunner — traits only
// where TS is host-shaped. TEB/PEB layout (constructor + attachRunner),
// DLL load refcounts, initialize/detach execution, export forwarder
// resolution, control-flow-guard table handling, TEB TLS slots,
// TEB FLS slots, and VirtualAlloc reservations are live over the flat
// image. Guest execution goes through `WindowsInvoker`, the Windows
// leg of the System V `SystemVInvoker` seam.
// -----------------------------------------------------------------



pub const TEB_BYTES: usize = 0x2000;
pub const PEB_BYTES: usize = 0x1000;

use quake_contracts::execution::{GuestAddress as ContractGuestAddress, GuestCallResult, GuestCallValue};

use crate::windows_kernel;

fn canonical_library(library: &str) -> String {
    let base = library.replace('\\', "/").rsplit('/').next().unwrap_or(library).to_lowercase();
    if base.ends_with(".dll") { base } else { format!("{base}.dll") }
}

/// Live TEB/PEB layout over a flat guest image.
#[derive(Clone, Debug)]
pub struct GuestImage {
    pub bytes: Vec<u8>,
    pub pointer_bytes: usize,
    /// Bump cursor for guest allocations (past the static TLS vector).
    pub alloc_cursor: usize,
}

impl GuestImage {
    pub fn new(pointer_bytes: usize) -> Self {
        // Static TLS vector lives at 0x8000 (TEB+0x2c/0x58 target); the bump
        // cursor starts past TEB (0x2000 bytes), PEB (0x1000 bytes) and the
        // 1024-entry static TLS vector.
        Self {
            bytes: vec![0u8; 0x40000],
            pointer_bytes,
            alloc_cursor: 0x8000 + 1024 * pointer_bytes,
        }
    }
    pub fn write_ptr(&mut self, offset: usize, value: u64) {
        if self.pointer_bytes == 4 {
            self.bytes[offset..offset + 4].copy_from_slice(&(value as u32).to_le_bytes());
        } else {
            self.bytes[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
        }
    }
    pub fn read_ptr(&self, offset: usize) -> u64 {
        if self.pointer_bytes == 4 {
            u32::from_le_bytes(self.bytes[offset..offset + 4].try_into().unwrap()) as u64
        } else {
            u64::from_le_bytes(self.bytes[offset..offset + 8].try_into().unwrap())
        }
    }
    pub fn write_u32(&mut self, offset: usize, value: u32) {
        self.bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    /// Bump-allocate `size` zeroed bytes at `alignment` (power of two);
    /// `None` when the flat image is exhausted (the production mapper would
    /// map a new region instead).
    pub fn alloc(&mut self, size: usize, alignment: usize) -> Option<usize> {
        let align = alignment.max(1);
        let aligned = (self.alloc_cursor + align - 1) & !(align - 1);
        let end = aligned.checked_add(size)?;
        if end > self.bytes.len() {
            return None;
        }
        self.alloc_cursor = end;
        self.bytes[aligned..end].fill(0);
        Some(aligned)
    }
}

/// One prepared PE image for export resolution (`PeImage` in
/// `guest/pe/image.ts`): identity, load base, and export table, plus the
/// attach/detach execution surface (`entryPoint` and TLS callbacks).
#[derive(Clone, Debug)]
pub struct LiveImage {
    pub id: String,
    pub base: u64,
    pub byte_length: u64,
    pub exports: Vec<PeExport>,
    /// `entryPoint` (`DllMain`): `None` when the image has no entry point.
    pub entry_point: Option<u64>,
    /// TLS callbacks (`tls.callbacks`), invoked around the entry point.
    pub tls_callbacks: Vec<u64>,
}

/// Guest code execution seam (`runner.invoke` in `runtime.ts`),
/// mirroring `SystemVInvoker` in `system_v_runtime.rs`. Calls one
/// guest entry point with pointer/integer argument slots. The real
/// runner (`x64_cpu` + `GuestCallRunner`) lives outside `quake-guest`.
pub trait WindowsInvoker {
    fn guest_call(
        &mut self,
        target: u64,
        arguments: &[GuestCallValue],
    ) -> Result<GuestCallResult, String>;
}

/// Wrap a flat guest offset as a Windows guest address.
fn windows_guest_address(offset: u64) -> ContractGuestAddress {
    ContractGuestAddress {
        address_space: "windows".to_string(),
        byte_offset: offset as i64,
    }
}

/// `guard-dispatch-check` stub (`#prepareCfg`, x64): preserves the
/// target and Windows register arguments around the checked host trap,
/// then tail-jumps through the target register.
pub fn cfg_dispatch_stub_bytes(check: u64) -> Vec<u8> {
    let mut code = vec![
        0x50, 0x51, 0x52, 0x41, 0x50, 0x41, 0x51, // push rax,rcx,rdx,r10,r11
        0x48, 0x83, 0xec, 0x20, // sub rsp,0x20
        0x48, 0x89, 0xc1, // mov rcx,rax
        0x48, 0xb8, // movabs rax,check (below)
    ];
    code.extend_from_slice(&check.to_le_bytes());
    code.extend_from_slice(&[
        0xff, 0xd0, // call rax
        0x48, 0x83, 0xc4, 0x20, // add rsp,0x20
        0x41, 0x59, 0x41, 0x58, 0x5a, 0x59, 0x58, // pop r9,r8,rdx,rcx,rax
        0xff, 0xe0, // jmp rax
    ]);
    code
}

fn symbol_name(symbol: &ExportSymbol) -> String {
    match symbol {
        ExportSymbol::Name { name, .. } => name.clone(),
        ExportSymbol::Ordinal(ordinal) => format!("#{ordinal}"),
    }
}

fn find_export<'a>(exports: &'a [PeExport], name: &str) -> Option<&'a PeExport> {
    if let Some(digits) = name.strip_prefix('#') {
        if let Ok(ordinal) = digits.parse::<u16>() {
            return exports.iter().find(|entry| matches!(&entry.symbol, ExportSymbol::Ordinal(found) if *found == ordinal));
        }
        return None;
    }
    exports.iter().find(|entry| matches!(&entry.symbol, ExportSymbol::Name { name: found, .. } if found == name))
}

/// Live Windows runtime: TEB/PEB setup + DLL load + attach/initialize
/// + PE export resolution + CFG + TEB TLS/FLS/reservations + execution leg.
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
    pub images: Vec<LiveImage>,
    pub data_exports: std::collections::HashMap<String, std::collections::HashMap<String, u64>>,
    pub host_imports: std::collections::HashMap<(String, String), u64>,
    pub cfg_check: Option<u64>,
    pub cfg_dispatch: Option<u64>,
    /// `TlsAlloc` indices (`host.tlsIndices`).
    pub tls_indices: std::collections::HashSet<u32>,
    /// Guest offset of the expansion TLS vector (0 = unallocated).
    /// Slot storage itself lives in the image (TEB slots + this vector).
    pub dynamic_tls: usize,
    /// `FlsAlloc` slots (`host.fiberSlots`).
    pub fiber_slots: std::collections::HashMap<u32, FiberSlot>,
    /// `VirtualAlloc` reservations (`host.reservations`): base -> (address, bytes).
    pub reservations: std::collections::HashMap<u64, (u64, usize)>,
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
        image.write_ptr(teb + self_off, teb as u64);
        image.write_ptr(teb + peb_off, peb as u64);
        image.write_ptr(teb + tls_off, tls as u64);
        // StackSelf: all pointer bits set (`(1n << width*8) - 1`).
        image.write_ptr(teb, u64::MAX);
        // Process/thread id at TEB+0x20/0x40 and +0x24/0x48
        let pid_off = if width == 4 { 0x20 } else { 0x40 };
        let tid_off = if width == 4 { 0x24 } else { 0x48 };
        image.write_u32(teb + pid_off, process_id);
        image.write_u32(teb + tid_off, thread_id);
        let mut runtime = Self {
            teb_offset: teb,
            peb_offset: peb,
            static_tls_offset: tls,
            process_id,
            thread_id,
            image,
            libraries: std::collections::HashMap::new(),
            library_refs: std::collections::HashMap::new(),
            initialized: std::collections::HashSet::new(),
            prepared: std::collections::HashSet::new(),
            cfg_targets: std::collections::HashSet::new(),
            runner_attached: false,
            budget: 1_000_000,
            images: Vec::new(),
            data_exports: std::collections::HashMap::new(),
            host_imports: std::collections::HashMap::new(),
            cfg_check: None,
            cfg_dispatch: None,
            tls_indices: std::collections::HashSet::new(),
            dynamic_tls: 0,
            fiber_slots: std::collections::HashMap::new(),
            reservations: std::collections::HashMap::new(),
        };
        // `installKernel` allocates the expansion TLS vector and points
        // TEB+0xf94/0x1780 at it; the constructor also seeds the
        // `msvcp140.dll` data exports the STL expects.
        runtime.init_teb_tls();
        let width = pointer_bytes;
        if let Some(address) = runtime.image.alloc(4, 16) {
            let _ = runtime.register_data(
                "msvcp140.dll",
                "?_Id_cnt@id@locale@std@@0HA",
                address as u64,
            );
        }
        if let Some(address) = runtime.image.alloc(width, 16) {
            let _ = runtime.register_data(
                "msvcp140.dll",
                "?id@?$numpunct@D@std@@2V0locale@2@A",
                address as u64,
            );
        }
        runtime
    }

    /// Expansion TLS vector (`installKernel`): 1024 pointers stored in
    /// the image; TEB+0xf94 (i386) / TEB+0x1780 (x64) points at it.
    fn init_teb_tls(&mut self) {
        let width = self.image.pointer_bytes;
        if let Some(base) = self.image.alloc(1024 * width, 16) {
            let slot_offset = if width == 4 { 0xf94 } else { 0x1780 };
            self.image
                .write_ptr(self.teb_offset + slot_offset, base as u64);
            self.dynamic_tls = base;
        }
    }

    /// Guest offset of the TLS slot for `index` (`tlsSlot` in
    /// `installKernel`): TEB slots below 64, the expansion vector at or
    /// above 64. `None` when the expansion vector is unallocated.
    fn tls_slot_offset(&self, index: u32) -> Option<usize> {
        let width = self.image.pointer_bytes;
        if index < 64 {
            let base_offset = if width == 4 { 0xe10 } else { 0x1480 };
            Some(self.teb_offset + base_offset + (index as usize) * width)
        } else if self.dynamic_tls == 0 {
            None
        } else {
            Some(self.dynamic_tls + ((index - 64) as usize) * width)
        }
    }

    /// `TlsAlloc`: first free index in `0..1088`; `None` when the table
    /// is full (the TS service returns `0xFFFFFFFF` then).
    pub fn tls_alloc(&mut self) -> Option<u32> {
        for index in 0..1088u32 {
            if !self.tls_indices.contains(&index) {
                self.tls_indices.insert(index);
                if let Some(slot) = self.tls_slot_offset(index) {
                    self.image.write_ptr(slot, 0);
                }
                return Some(index);
            }
        }
        None
    }

    /// `TlsFree`: `false` + `ERROR_INVALID_PARAMETER` (87) when unknown.
    pub fn tls_free(&mut self, index: u32) -> bool {
        if self.tls_indices.remove(&index) {
            true
        } else {
            self.set_last_error(87);
            false
        }
    }

    /// `TlsGetValue`: outer `None` = unknown index (`ERROR_INVALID_PARAMETER`
    /// 87); `Some(None)` = stored null (`lastError` 0); `Some(Some(value))`
    /// = stored pointer (`lastError` 0).
    pub fn tls_get(&mut self, index: u32) -> Option<Option<u64>> {
        if !self.tls_indices.contains(&index) {
            self.set_last_error(87);
            return None;
        }
        self.set_last_error(0);
        let slot = self.tls_slot_offset(index)?;
        let value = self.image.read_ptr(slot);
        Some(if value == 0 { None } else { Some(value) })
    }

    /// `TlsSetValue`: `false` + last error 87 when the index is unknown.
    pub fn tls_set(&mut self, index: u32, value: Option<u64>) -> bool {
        if !self.tls_indices.contains(&index) {
            self.set_last_error(87);
            return false;
        }
        if let Some(slot) = self.tls_slot_offset(index) {
            self.image.write_ptr(slot, value.unwrap_or(0));
        }
        true
    }

    fn overlaps_reservation(&self, base: u64, bytes: usize) -> bool {
        self.reservations.values().any(|&(other_base, other_bytes)| {
            let other_end = other_base.wrapping_add(other_bytes as u64);
            let end = base.wrapping_add(bytes as u64);
            base < other_end && other_base < end
        })
    }

    /// `VirtualAlloc` over recorded reservations (flat image).
    /// `Err` mirrors the TS `UnsupportedWindowsImport` throw for
    /// unsupported flags/protection; `Ok(None)` is the null return
    /// (`ERROR_INVALID_ADDRESS` 487).
    pub fn virtual_alloc(
        &mut self,
        requested: Option<u64>,
        size: usize,
        flags: u32,
        protection: u32,
    ) -> Result<Option<u64>, String> {
        if size == 0
            || (flags & !(0x1000 | 0x2000 | 0x100000)) != 0
            || windows_kernel::virtual_protection(protection).is_none()
        {
            return Err("unsupported allocation flags/protection".to_string());
        }
        fn page_round(value: usize) -> usize {
            value.saturating_add(4095) & !4095
        }
        if (flags & 0x2000) != 0 || requested.is_none() {
            let (base, recorded_bytes) = match requested {
                None => {
                    let bytes = page_round(size);
                    match self.image.alloc(bytes, 65536) {
                        Some(offset) => (offset as u64, bytes),
                        None => {
                            self.set_last_error(487);
                            return Ok(None);
                        }
                    }
                }
                Some(address) => {
                    let range_base = address & !65535;
                    let bytes =
                        page_round((address - range_base) as usize + size);
                    let fits = (range_base as usize)
                        .checked_add(bytes)
                        .is_some_and(|end| end <= self.image.bytes.len());
                    if bytes == 0 || !fits || self.overlaps_reservation(range_base, bytes) {
                        self.set_last_error(487);
                        return Ok(None);
                    }
                    self.image.bytes[range_base as usize..range_base as usize + bytes]
                        .fill(0);
                    (range_base, bytes)
                }
            };
            self.reservations.insert(base, (base, recorded_bytes));
            Ok(Some(base))
        } else {
            let requested = requested.unwrap_or(0);
            let base = requested & !4095;
            let bytes = page_round((requested - base) as usize + size);
            let contained = self.reservations.values().any(|&(other_base, other_bytes)| {
                base >= other_base
                    && base
                        .checked_add(bytes as u64)
                        .is_some_and(|end| end <= other_base + other_bytes as u64)
            });
            if !contained {
                self.set_last_error(487);
                return Ok(None);
            }
            Ok(Some(base))
        }
    }

    /// `VirtualFree`: `MEM_RELEASE` (0x8000, size 0) drops the reservation;
    /// `MEM_FREE` (0x4000, size > 0) zeroes the committed range. Other
    /// combinations set last error 87 and return `false`.
    pub fn virtual_free(&mut self, address: u64, size: usize, flags: u32) -> bool {
        if flags == 0x8000 && size == 0 {
            return self.reservations.remove(&address).is_some();
        }
        if flags == 0x4000 && size > 0 {
            let contained = self.reservations.values().any(|&(base, bytes)| {
                address >= base
                    && address
                        .checked_add(size as u64)
                        .is_some_and(|end| end <= base + bytes as u64)
            });
            if !contained {
                return false;
            }
            let start = address as usize;
            if let Some(end) = start.checked_add(size) {
                if end <= self.image.bytes.len() {
                    self.image.bytes[start..end].fill(0);
                }
            }
            return true;
        }
        self.set_last_error(87);
        false
    }

    /// `FlsAlloc`: first free index in `0..128`.
    pub fn fls_alloc(&mut self, callback: Option<u64>) -> Result<u32, String> {
        for index in 0..128u32 {
            if !self.fiber_slots.contains_key(&index) {
                self.fiber_slots
                    .insert(index, FiberSlot { callback, value: None });
                return Ok(index);
            }
        }
        self.set_last_error(8);
        Err("Windows fiber slot table is full".to_string())
    }

    /// `FlsGetValue`: outer `None` = unknown index (last error 87);
    /// `Some` = stored value (`lastError` 0).
    pub fn fls_get(&mut self, index: u32) -> Option<Option<u64>> {
        let value = self.fiber_slots.get(&index).map(|slot| slot.value);
        match value {
            Some(slot_value) => {
                self.set_last_error(0);
                Some(slot_value)
            }
            None => {
                self.set_last_error(87);
                None
            }
        }
    }

    /// `FlsSetValue`: `false` + last error 87 when the index is unknown.
    pub fn fls_set(&mut self, index: u32, value: Option<u64>) -> bool {
        if let Some(slot) = self.fiber_slots.get_mut(&index) {
            slot.value = value;
            true
        } else {
            self.set_last_error(87);
            false
        }
    }

    /// `FlsFree`: drops the slot and invokes a non-null cleanup callback
    /// with the stored value (`host.invoke`, system convention).
    pub fn fls_free(
        &mut self,
        index: u32,
        invoker: &mut dyn WindowsInvoker,
    ) -> Result<bool, String> {
        let Some(slot) = self.fiber_slots.remove(&index) else {
            self.set_last_error(87);
            return Ok(false);
        };
        if let (Some(callback), Some(value)) = (slot.callback, slot.value) {
            let arguments = vec![GuestCallValue::Pointer(Some(windows_guest_address(value)))];
            invoker.guest_call(callback, &arguments)?;
        }
        Ok(true)
    }

    /// `invoke`: run one guest target through the caller-provided runner
    /// seam. Signature/convention selection is runner-side; the flat
    /// image only needs the call itself.
    pub fn invoke(
        &self,
        invoker: &mut dyn WindowsInvoker,
        target: u64,
        arguments: &[GuestCallValue],
    ) -> Result<GuestCallResult, String> {
        invoker.guest_call(target, arguments)
    }

    /// One attach/detach notification (`#notification`): `(base, reason,
    /// null)` over the kernel32 Windows-x64 signature.
    fn notify(
        &self,
        target: u64,
        reason: u32,
        base: u64,
        invoker: &mut dyn WindowsInvoker,
    ) -> Result<GuestCallResult, String> {
        let arguments = vec![
            GuestCallValue::Pointer(Some(windows_guest_address(base))),
            GuestCallValue::Uint32(reason),
            GuestCallValue::Pointer(None),
        ];
        invoker.guest_call(target, &arguments)
    }

    /// `initialize` with execution: prepare the image, run TLS callbacks
    /// (attach), then the entry point, which must return a nonzero
    /// `int32` (`DLL_PROCESS_ATTACH`).
    pub fn initialize_with(
        &mut self,
        library: &str,
        instruction_budget: u64,
        invoker: &mut dyn WindowsInvoker,
    ) -> Result<(), String> {
        let normalized = canonical_library(library);
        if self.initialized.contains(&normalized) {
            return Ok(());
        }
        if !self
            .images
            .iter()
            .any(|item| canonical_library(&item.id) == normalized)
        {
            return Err(format!("Windows image {library} is not registered"));
        }
        self.prepare_image(library)?;
        self.budget = instruction_budget;
        let image = self
            .images
            .iter()
            .find(|item| canonical_library(&item.id) == normalized)
            .cloned()
            .ok_or_else(|| format!("Windows image {library} is not registered"))?;
        for callback in &image.tls_callbacks {
            self.notify(*callback, 1, image.base, invoker)?;
        }
        if let Some(entry_point) = image.entry_point {
            let result = self.notify(entry_point, 1, image.base, invoker)?;
            let attached = matches!(&result, GuestCallResult::Value(GuestCallValue::Int32(value)) if *value != 0);
            if !attached {
                return Err(format!("Windows DLL_PROCESS_ATTACH failed: {}", image.id));
            }
        }
        self.initialized.insert(normalized);
        Ok(())
    }

    /// `detach` with execution: entry point (detach), then TLS callbacks.
    pub fn detach_with(
        &mut self,
        library: &str,
        instruction_budget: u64,
        invoker: &mut dyn WindowsInvoker,
    ) -> Result<(), String> {
        let normalized = canonical_library(library);
        if !self.initialized.contains(&normalized) {
            return Ok(());
        }
        let Some(image) = self
            .images
            .iter()
            .find(|item| canonical_library(&item.id) == normalized)
            .cloned()
        else {
            return Ok(());
        };
        self.budget = instruction_budget;
        if let Some(entry_point) = image.entry_point {
            self.notify(entry_point, 0, image.base, invoker)?;
        }
        for callback in &image.tls_callbacks {
            self.notify(*callback, 0, image.base, invoker)?;
        }
        self.initialized.remove(&normalized);
        Ok(())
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
    /// Register a prepared PE image for export resolution.
    pub fn register_image(&mut self, library: &str, base: u64, byte_length: u64, exports: Vec<PeExport>) {
        self.register_image_with(library, base, byte_length, exports, None, Vec::new());
    }

    /// Register a prepared PE image with its attach/detach execution
    /// surface (`entryPoint` + TLS callbacks).
    pub fn register_image_with(
        &mut self,
        library: &str,
        base: u64,
        byte_length: u64,
        exports: Vec<PeExport>,
        entry_point: Option<u64>,
        tls_callbacks: Vec<u64>,
    ) {
        let key = canonical_library(library);
        self.images.retain(|item| canonical_library(&item.id) != key);
        self.images.push(LiveImage {
            id: library.to_string(),
            base,
            byte_length,
            exports,
            entry_point,
            tls_callbacks,
        });
        self.libraries.entry(key).or_insert(base);
    }
    /// `resolvePeExport`: follow forwarder chains over registered images.
    /// Returns `(image_id, guest_address)` with base applied to the RVA.
    pub fn resolve_export(&self, library: &str, symbol: ExportSymbol) -> Result<(String, u64), String> {
        let wanted = canonical_library(library);
        let image = self
            .images
            .iter()
            .find(|item| canonical_library(&item.id) == wanted)
            .ok_or_else(|| format!("PE exports: unresolved library {library}"))?;
        let pointer_bytes = self.image.pointer_bytes as u8;
        let start = PeImageExports { id: image.id.clone(), pointer_bytes, exports: image.exports.clone() };
        let images = self.images.clone();
        let resolved = resolve_pe_export(&start, symbol, &|forwarded: &str| {
            let key = canonical_library(forwarded);
            images
                .iter()
                .find(|item| canonical_library(&item.id) == key)
                .map(|item| PeImageExports { id: item.id.clone(), pointer_bytes, exports: item.exports.clone() })
        })?;
        let base = images
            .iter()
            .find(|item| item.id == resolved.image_id)
            .map(|item| item.base)
            .unwrap_or(0);
        Ok((resolved.image_id.clone(), base.wrapping_add(resolved.address)))
    }
    /// `resolveAddress`: walk export chains to a guest address.
    pub fn resolve_address(&self, library: &str, name: &str) -> Option<u64> {
        let mut seen: HashMap<String, HashSet<String>> = HashMap::new();
        let mut current_library = library.to_string();
        let mut current_name = name.to_string();
        for _ in 0..128 {
            let normalized = canonical_library(&current_library);
            let seen_names = seen.entry(normalized.clone()).or_default();
            if seen_names.contains(&current_name) {
                return None;
            }
            seen_names.insert(current_name.clone());
            let image = self.images.iter().find(|item| canonical_library(&item.id) == normalized);
            let Some(image) = image else {
                if let Some(address) = self.host_imports.get(&(normalized.clone(), current_name.clone())) {
                    return Some(*address);
                }
                if let Some(map) = self.data_exports.get(&normalized) {
                    return map.get(&current_name).copied();
                }
                return None;
            };
            let exported = find_export(&image.exports, &current_name)?;
            match exported.target.clone() {
                ExportTarget::Address(rva) => return Some(image.base.wrapping_add(rva)),
                ExportTarget::Forward { library: forwarded, symbol } => {
                    current_library = forwarded;
                    current_name = symbol_name(&symbol);
                }
            }
        }
        None
    }
    /// `resolve` (data, guest-image, then host arms).
    pub fn resolve_import(&self, library: &str, symbol: &ExportSymbol) -> Result<u64, String> {
        self.resolve_import_inner(library, symbol, None)
    }

    /// `resolve` with `guest !== requesting`: an image never satisfies
    /// its own imports (a `forwarder` chain still goes through).
    pub fn resolve_import_excluding(
        &self,
        library: &str,
        symbol: &ExportSymbol,
        requesting_library: &str,
    ) -> Result<u64, String> {
        self.resolve_import_inner(library, symbol, Some(canonical_library(requesting_library)))
    }

    fn resolve_import_inner(
        &self,
        library: &str,
        symbol: &ExportSymbol,
        requesting: Option<String>,
    ) -> Result<u64, String> {
        let normalized = canonical_library(library);
        let name = symbol_name(symbol);
        if let Some(address) = self.data_exports.get(&normalized).and_then(|map| map.get(&name)) {
            return Ok(*address);
        }
        let image = self.images.iter().find(|item| canonical_library(&item.id) == normalized);
        if let Some(image) = image {
            if Some(canonical_library(&image.id)) != requesting {
                let (_, address) = self.resolve_export(library, symbol.clone())?;
                return Ok(address);
            }
        }
        if let Some(address) = self.host_imports.get(&(normalized.clone(), name.clone())) {
            return Ok(*address);
        }
        Err(format!("unresolved import {normalized}!{name}"))
    }
    /// `registerData`: record a data export address.
    pub fn register_data(&mut self, library: &str, name: &str, address: u64) -> Result<u64, String> {
        let normalized = canonical_library(library);
        let duplicate = self
            .data_exports
            .get(&normalized)
            .is_some_and(|map| map.contains_key(name))
            || self.host_imports.contains_key(&(normalized.clone(), name.to_string()));
        if duplicate {
            return Err(format!("Duplicate Windows data export {normalized}!{name}"));
        }
        self.data_exports.entry(normalized.clone()).or_default().insert(name.to_string(), address);
        if !self.libraries.contains_key(&normalized) {
            let handle = 0x1000_0000u64.wrapping_add(self.libraries.len() as u64);
            self.libraries.insert(normalized, handle);
        }
        Ok(address)
    }
    /// Install a host service address (`register`/`service` subset).
    pub fn register_host_import(&mut self, library: &str, name: &str, address: u64) -> bool {
        let normalized = canonical_library(library);
        let key = (normalized.clone(), name.to_string());
        if self.host_imports.contains_key(&key)
            || self.data_exports.get(&normalized).is_some_and(|map| map.contains_key(name))
        {
            return false;
        }
        self.host_imports.insert(key, address);
        if !self.libraries.contains_key(&normalized) {
            let handle = 0x1000_0000u64.wrapping_add(self.libraries.len() as u64);
            self.libraries.insert(normalized, handle);
        }
        true
    }
    /// `libraryHandle` lookup over images and supported tables.
    pub fn resolve_library_handle(&self, library: &str) -> Option<u64> {
        let normalized = canonical_library(library);
        if let Some(image) = self.images.iter().find(|item| canonical_library(&item.id) == normalized) {
            return Some(image.base);
        }
        let has_host = self.host_imports.keys().any(|(key, _)| *key == normalized);
        let has_data = self.data_exports.get(&normalized).is_some_and(|map| !map.is_empty());
        if has_host || has_data {
            self.libraries.get(&normalized).copied()
        } else {
            None
        }
    }
    /// `libraryName`: handle to canonical library name.
    pub fn library_name(&self, handle: u64) -> Option<String> {
        for (name, address) in &self.libraries {
            if *address == handle {
                return Some(name.clone());
            }
        }
        for image in &self.images {
            if image.base == handle {
                return Some(canonical_library(&image.id));
            }
        }
        None
    }
    /// `prepareImage`: register + mark prepared (import binding and
    /// TLS setup are renderer-side; prepare gates init).
    pub fn prepare_image(&mut self, library: &str) -> Result<(), String> {
        let normalized = canonical_library(library);
        if self.prepared.contains(&normalized) {
            return Ok(());
        }
        if !self.images.iter().any(|item| canonical_library(&item.id) == normalized) {
            return Err(format!("Windows image {library} is not registered"));
        }
        self.prepared.insert(normalized);
        Ok(())
    }
    pub fn set_cfg_checks(&mut self, check: Option<u64>, dispatch: Option<u64>) {
        self.cfg_check = check;
        self.cfg_dispatch = dispatch;
    }
    /// `#prepareCfg`: validate the load-configuration target table
    /// and populate `cfgTargets` (`control-flow-guard` in `runtime.ts`).
    pub fn prepare_cfg(
        &mut self,
        guard_flags: u32,
        dll_characteristics: u16,
        config_bytes: &[u8],
        table_bytes: &[u8],
        image_base: u64,
        image_len: u64,
    ) -> Result<(), String> {
        if (dll_characteristics & 0x4000) == 0 || (guard_flags & 0x100) == 0 {
            return Ok(());
        }
        let width = self.image.pointer_bytes;
        let table_offset = if width == 4 { 80 } else { 128 };
        if config_bytes.len() < table_offset + width * 2 {
            return Err("Truncated CFG load configuration".to_string());
        }
        let read_ptr = |bytes: &[u8], offset: usize| -> u64 {
            if width == 4 {
                u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as u64
            } else {
                u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap())
            }
        };
        let table = read_ptr(config_bytes, table_offset);
        let count = read_ptr(config_bytes, table_offset + width);
        let extra = (guard_flags >> 28) as usize;
        let stride = extra + 4;
        if count > image_len / stride as u64 {
            return Err("Invalid CFG target count".to_string());
        }
        if count != 0 && table == 0 {
            return Err("Null CFG target table".to_string());
        }
        let needed = (count as usize).checked_mul(stride).unwrap_or(usize::MAX);
        if table_bytes.len() < needed {
            return Err("Truncated CFG target table".to_string());
        }
        let mut previous: i64 = -1;
        for index in 0..count as usize {
            let entry = &table_bytes[index * stride..(index + 1) * stride];
            let rva = u32::from_le_bytes(entry[0..4].try_into().unwrap()) as u64;
            let flags = if extra == 0 { 0u64 } else { entry[4] as u64 };
            if (rva as i64) <= previous
                || rva >= image_len
                || (flags & !3) != 0
                || entry[5..].iter().any(|&byte| byte != 0)
            {
                return Err("Invalid/unsupported CFG function metadata".to_string());
            }
            previous = rva as i64;
            if (flags & 1) != 0 || ((flags & 2) != 0 && (guard_flags & 0x8000) != 0) {
                continue;
            }
            let address = image_base.wrapping_add(rva);
            if address == 0 {
                return Err("Invalid/unsupported CFG function metadata".to_string());
            }
            self.cfg_targets.insert(address);
        }
        if self.cfg_check.is_none() {
            self.cfg_check = self.resolve_address("quake-runtime.dll", "guard-check");
        }
        if self.cfg_dispatch.is_none() {
            self.cfg_dispatch = self.resolve_address("quake-runtime.dll", "guard-dispatch-check");
        }
        let _ = self.install_cfg_dispatch_stub();
        Ok(())
    }
    /// `#validateCfg`: an indirect target must be a recorded CFG
    /// target (or a bound host trap) with a mapped address.
    pub fn validate_cfg(&self, target: u64, has_bound_trap: bool) -> Result<(), String> {
        let valid = self.cfg_targets.contains(&target) || has_bound_trap;
        if !valid || target == 0 {
            return Err(format!("invalid indirect target 0x{target:x}"));
        }
        Ok(())
    }
    /// Patch the load-configuration guard slots with recorded checks.
    pub fn patch_cfg_slots(&mut self, check_slot: Option<usize>, dispatch_slot: Option<usize>) -> Result<(), String> {
        let width = self.image.pointer_bytes;
        let in_image = |image: &GuestImage, slot: usize| -> bool {
            slot.checked_add(width).is_some_and(|end| end <= image.bytes.len())
        };
        if let Some(slot) = check_slot {
            if let Some(value) = self.cfg_check {
                if !in_image(&self.image, slot) {
                    return Err("Unmapped CFG pointer slot".to_string());
                }
                self.image.write_ptr(slot, value);
            }
        }
        if let Some(slot) = dispatch_slot {
            if let Some(value) = self.cfg_dispatch {
                if !in_image(&self.image, slot) {
                    return Err("Unmapped CFG pointer slot".to_string());
                }
                self.image.write_ptr(slot, value);
            }
        }
        Ok(())
    }

    /// Allocate + write the x64 dispatch stub when the checker address
    /// is known (`#prepareCfg`); `None` for i386 (the TS service throws
    /// `UnsupportedWindowsImport` for the i386 dispatch convention)
    /// or when no checker is bound.
    pub fn install_cfg_dispatch_stub(&mut self) -> Option<u64> {
        if self.image.pointer_bytes != 8 {
            return None;
        }
        if self.cfg_dispatch.is_some() {
            return self.cfg_dispatch;
        }
        let check = self.cfg_check?;
        let code = cfg_dispatch_stub_bytes(check);
        let address = self.image.alloc(code.len(), 16)? as u64;
        let start = address as usize;
        self.image.bytes[start..start + code.len()].copy_from_slice(&code);
        self.cfg_dispatch = Some(address);
        Some(address)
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

