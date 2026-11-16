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
// where TS is host-shaped. TEB/PEB layout, DLL load refcounts,
// initialize/attachRunner bookkeeping, export forwarder resolution,
// and control-flow-guard table handling are live over the existing
// heap/TLS/FLS tables.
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

/// One prepared PE image for export resolution (`PeImage` in
/// `guest/pe/image.ts`): identity, load base, and export table.
#[derive(Clone, Debug)]
pub struct LiveImage {
    pub id: String,
    pub base: u64,
    pub byte_length: u64,
    pub exports: Vec<PeExport>,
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
/// + PE export resolution + CFG.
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
        Self{ teb_offset: teb, peb_offset: peb, static_tls_offset: tls, process_id, thread_id, image, libraries: std::collections::HashMap::new(), library_refs: std::collections::HashMap::new(), initialized: std::collections::HashSet::new(), prepared: std::collections::HashSet::new(), cfg_targets: std::collections::HashSet::new(), runner_attached: false, budget: 1_000_000, images: Vec::new(), data_exports: std::collections::HashMap::new(), host_imports: std::collections::HashMap::new(), cfg_check: None, cfg_dispatch: None }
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
        let key = canonical_library(library);
        self.images.retain(|item| canonical_library(&item.id) != key);
        self.images.push(LiveImage { id: library.to_string(), base, byte_length, exports });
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
        let normalized = canonical_library(library);
        let name = symbol_name(symbol);
        if let Some(address) = self.data_exports.get(&normalized).and_then(|map| map.get(&name)) {
            return Ok(*address);
        }
        if self.images.iter().any(|item| canonical_library(&item.id) == normalized) {
            let (_, address) = self.resolve_export(library, symbol.clone())?;
            return Ok(address);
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

