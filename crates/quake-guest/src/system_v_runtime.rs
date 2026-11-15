// SPDX-License-Identifier: GPL-2.0-or-later
//! System V guest process: TLS/TCB setup, import resolution, lifecycle.
//! Port of `src/guest/runtime/system-v/runtime.ts` (`SystemVGuestRuntime`)
//! minus actual guest code execution (the `GuestCallRunner` / CPU stays
//! cross-crate; every execution step goes through a caller-provided
//! `SystemVInvoker`, same interface shape as `host.invoke` in TS).
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod system_v_runtime;` to
//! `crates/quake-guest/src/lib.rs` next to `pub mod system_v_libc;`.
//!
//! Guest addresses are `u64` byte offsets into a flat memory; the
//! production binding wraps them as
//! `GuestAddress { address_space, byte_offset }`. TLS blocks, the DTV,
//! errno, argv/envp vectors, heap table, symbol registry (with
//! `SystemVImportCoverage`-compatible records) and the
//! Loaded→….→Finalized lifecycle machine mirror TS one-to-one.

use std::collections::{HashMap, HashSet};

use quake_contracts::execution::{
    GuestCallResult, GuestCallValue, NativeAbi, NativeAbiKind, NativeCallKind,
};

use crate::elf::inspect_elf;
use crate::elf_load::{
    load_elf, ElfImportResolver, ElfLoadOptions, ElfLoadedImage, ElfTlsResolution, TlsBindings,
};

/// System V libraries served by the runtime (`libraries` in runtime.ts).
pub const SYSTEM_V_LIBRARIES: [&str; 6] = [
    "libc.so.6",
    "libm.so.6",
    "libstdc++.so.6",
    "libgcc_s.so.1",
    "ld-linux.so.2",
    "ld-linux-x86-64.so.2",
];

/// `SystemVImportCoverage.support` kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportSupport {
    Implemented,
    UnsupportedFunction,
    UnsupportedData,
}

impl ImportSupport {
    pub fn name(self) -> &'static str {
        match self {
            ImportSupport::Implemented => "implemented",
            ImportSupport::UnsupportedFunction => "unsupported-function",
            ImportSupport::UnsupportedData => "unsupported-data",
        }
    }
}

/// Import coverage record (`SystemVImportCoverage`).
#[derive(Clone, Debug, PartialEq)]
pub struct ImportCoverage {
    pub library: String,
    pub name: String,
    pub version: Option<String>,
    pub support: ImportSupport,
    pub reached: usize,
}

/// One function/data resolution (`SymbolEntry` in runtime.ts).
#[derive(Clone, Debug, PartialEq)]
pub struct SymbolEntry {
    pub coverage: ImportCoverage,
    /// Provider guest address (host trap slot or guest data object).
    pub address: u64,
    pub is_host: bool,
    pub byte_length: Option<usize>,
}

/// Import resolution outcome (`GuestImportResolution` subset).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportResolution {
    /// Host callback trap slot.
    Host(u64),
    /// Guest data symbol.
    Guest(u64),
    /// Weak symbol / self-export with no provider: keep null.
    Unresolved,
    /// No provider and not weak: a not-implemented function was registered.
    UnsupportedFunction(u64),
}

/// Guest code execution seam (`runner.invoke` in runtime.ts).
/// Calls one guest entry point with pointer/integer argument slots.
/// The real runner (`x64_cpu` + `GuestCallRunner`) lives outside
/// `quake-guest`; tests inject a recording mock.
pub trait SystemVInvoker {
    fn guest_call(
        &mut self,
        target: u64,
        arguments: &[GuestCallValue],
    ) -> Result<GuestCallResult, String>;
}

/// `SystemVCapabilities` stdio surface (mirrors `SystemVStdio` caps).
pub struct SystemVCapabilities {
    pub now_seconds: Option<i64>,
    pub standard_input: Option<Box<dyn FnMut(usize) -> Vec<u8>>>,
    pub standard_output: Option<Box<dyn FnMut(&'static str, &[u8]) -> usize>>,
    pub standard_flush: Option<Box<dyn FnMut(&'static str) -> i32>>,
    pub output_is_terminal: bool,
}

impl SystemVCapabilities {
    pub fn none() -> Self {
        Self {
            now_seconds: None,
            standard_input: None,
            standard_output: None,
            standard_flush: None,
            output_is_terminal: false,
        }
    }
}

/// Image lifecycle state (`Lifecycle.state`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageState {
    Loaded,
    Initializing,
    Initialized,
    Finalizing,
    Finalized,
    Failed,
}

impl ImageState {
    pub fn name(self) -> &'static str {
        match self {
            ImageState::Loaded => "loaded",
            ImageState::Initializing => "initializing",
            ImageState::Initialized => "initialized",
            ImageState::Finalizing => "finalizing",
            ImageState::Finalized => "finalized",
            ImageState::Failed => "failed",
        }
    }
}

/// Registered image (lifecycle + initializer addresses).
#[derive(Clone, Debug)]
pub struct LifecycleImage {
    pub module: String,
    pub soname: Option<String>,
    pub state: ImageState,
    pub preinitializers: Vec<u64>,
    pub initializers: Vec<u64>,
    pub finalizers: Vec<u64>,
    pub needed_libraries: Vec<String>,
    /// Full guest image when loaded through [`SystemVGuestRuntime::load`].
    pub guest_image: Option<ElfLoadedImage>,
}

/// One TLS module block (`TlsBlock` in runtime.ts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TlsBlock {
    pub module: String,
    pub module_id: u64,
    pub address: u64,
    pub byte_length: u64,
}

/// Deferred destructor (`Destructor` in runtime.ts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destructor {
    pub target: u64,
    pub argument: Option<u64>,
    pub dso: Option<u64>,
    pub called: bool,
}

/// Lifecycle trace entry (`lifecycleTrace`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleTrace {
    pub module: String,
    pub phase: &'static str,
    pub target: u64,
}

/// `SystemVGuestRuntime` (flat-memory process; one thread).
pub struct SystemVGuestRuntime {
    pointer_bytes: u8,
    memory: Vec<u8>,
    capabilities: SystemVCapabilities,
    thread_pointer: u64,
    errno_address: u64,
    dtv: u64,
    argv_address: u64,
    envp_address: u64,
    argc: usize,
    pub empty_string_representation: u64,
    symbols: HashMap<String, SymbolEntry>,
    images: Vec<LifecycleImage>,
    heap: HashMap<u64, usize>,
    tls: Vec<TlsBlock>,
    tls_used: u64,
    destructors: Vec<Destructor>,
    lifecycle_trace: Vec<LifecycleTrace>,
    loading: bool,
    instruction_budget: u32,
    /// Borrowed guest-image address space (loaded images).
    image_ranges: Vec<(u64, u64)>,
}

fn symbol_key(library: &str, name: &str, version: Option<&str>) -> String {
    format!("{library}:{name}@{}", version.unwrap_or(""))
}

impl SystemVGuestRuntime {
    /// Build the process: static TLS area + TCB, DTV, errno slot,
    /// argv/envp vectors and the empty-string-representation data symbol.
    pub fn new(
        pointer_bytes: u8,
        argv: &[&str],
        environment: &[&str],
        capabilities: SystemVCapabilities,
    ) -> Result<Self, String> {
        if pointer_bytes != 4 && pointer_bytes != 8 {
            return Err("System V pointer width must be 4 or 8".to_string());
        }
        let mut runtime = Self {
            pointer_bytes,
            memory: Vec::new(),
            capabilities,
            thread_pointer: 0,
            errno_address: 0,
            dtv: 0,
            argv_address: 0,
            envp_address: 0,
            argc: argv.len(),
            image_ranges: Vec::new(),
            empty_string_representation: 0,
            symbols: HashMap::new(),
            images: Vec::new(),
            heap: HashMap::new(),
            tls: Vec::new(),
            tls_used: 0,
            destructors: Vec::new(),
            lifecycle_trace: Vec::new(),
            loading: false,
            instruction_budget: 100_000,
        };
        // TS allocates 0x11000 and puts the thread pointer at +0x10000.
        let tls_area = runtime.alloc_static(0x11000)?;
        runtime.thread_pointer = tls_area + 0x10000;
        runtime.write_pointer(runtime.thread_pointer, runtime.thread_pointer)?;
        runtime.write_pointer(
            runtime.thread_pointer + 2 * runtime.pointer_bytes as u64,
            runtime.thread_pointer,
        )?;
        let dtv_allocation = runtime.alloc_static(1026 * 2 * runtime.pointer_bytes as usize)?;
        runtime.dtv = dtv_allocation + 2 * runtime.pointer_bytes as u64;
        runtime.write_unsigned(dtv_allocation, runtime.pointer_bytes as usize, 1024)?;
        runtime.write_unsigned(runtime.dtv, runtime.pointer_bytes as usize, 1)?;
        runtime.write_pointer(
            runtime.thread_pointer + runtime.pointer_bytes as u64,
            runtime.dtv,
        )?;
        runtime.errno_address = runtime.alloc_static(4)?;
        runtime.argv_address = runtime.strings(argv)?;
        runtime.envp_address = runtime.strings(environment)?;
        runtime.empty_string_representation = runtime.alloc_static(4 * runtime.pointer_bytes as usize)?;
        runtime.register_data(
            "libstdc++.so.6",
            "_ZNSs4_Rep20_S_empty_rep_storageE",
            Some("GLIBCXX_3.4"),
            runtime.empty_string_representation,
            4 * runtime.pointer_bytes as usize,
        )?;
        Ok(runtime)
    }

    /// Native ABI for this pointer width (`signature` in runtime.ts).
    pub fn native_abi(&self) -> NativeAbi {
        if self.pointer_bytes == 8 {
            NativeAbi {
                kind: NativeAbiKind::LinuxX8664,
                pointer_bytes: 8,
                call: NativeCallKind::SystemVX8664,
            }
        } else {
            NativeAbi {
                kind: NativeAbiKind::LinuxI386,
                pointer_bytes: 4,
                call: NativeCallKind::SystemVI386,
            }
        }
    }

    pub fn pointer_bytes(&self) -> u8 {
        self.pointer_bytes
    }

    pub fn thread_pointer(&self) -> u64 {
        self.thread_pointer
    }

    pub fn errno_address(&self) -> u64 {
        self.errno_address
    }

    pub fn argv_address(&self) -> u64 {
        self.argv_address
    }

    pub fn envp_address(&self) -> u64 {
        self.envp_address
    }

    pub fn errno(&self) -> i32 {
        self.read_u32(self.errno_address)
           .map(|value| value as i32)
            .unwrap_or(0)
    }

    pub fn set_errno(&mut self, value: i32) -> Result<(), String> {
        self.write_u32(self.errno_address, value as u32)
    }

    pub fn memory(&self) -> &[u8] {
        &self.memory
    }

    pub fn memory_mut(&mut self) -> &mut Vec<u8> {
        &mut self.memory
    }

    fn ensure(&mut self, address: u64, size: usize) -> Result<(), String> {
        let start = address as usize;
        let end = start
            .checked_add(size)
            .ok_or_else(|| "System V guest range overflows".to_string())?;
        if end > self.memory.len() {
            self.memory.resize(end, 0);
        }
        Ok(())
    }

    fn check_range(&self, address: u64, size: usize) -> Result<(), String> {
        let start = address as usize;
        if start.checked_add(size).is_none_or(|end| end > self.memory.len()) {
            return Err(format!("guest range {start}+{size} is out of range"));
        }
        Ok(())
    }

    pub fn read_u8(&self, address: u64) -> Result<u8, String> {
        self.check_range(address, 1)?;
        Ok(self.memory[address as usize])
    }

    pub fn read_u32(&self, address: u64) -> Result<u32, String> {
        self.check_range(address, 4)?;
        let at = address as usize;
        Ok(u32::from_le_bytes(self.memory[at..at + 4].try_into().unwrap()))
    }

    pub fn read_u64(&self, address: u64) -> Result<u64, String> {
        self.check_range(address, 8)?;
        let at = address as usize;
        Ok(u64::from_le_bytes(self.memory[at..at + 8].try_into().unwrap()))
    }

    pub fn write_u32(&mut self, address: u64, value: u32) -> Result<(), String> {
        self.ensure(address, 4)?;
        let at = address as usize;
        self.memory[at..at + 4].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    pub fn write_u64(&mut self, address: u64, value: u64) -> Result<(), String> {
        self.ensure(address, 8)?;
        let at = address as usize;
        self.memory[at..at + 8].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    pub fn read_unsigned(&self, address: u64, width: usize) -> Result<u64, String> {
        match width {
            1 => Ok(self.read_u8(address)? as u64),
            4 => Ok(self.read_u32(address)? as u64),
            8 => self.read_u64(address),
            _ => Err(format!("unsupported read width {width}")),
        }
    }

    pub fn write_unsigned(
        &mut self,
        address: u64,
        width: usize,
        value: u64,
    ) -> Result<(), String> {
        match width {
            1 => {
                self.ensure(address, 1)?;
                self.memory[address as usize] = value as u8;
                Ok(())
            }
            4 => self.write_u32(address, value as u32),
            8 => self.write_u64(address, value),
            _ => Err(format!("unsupported write width {width}")),
        }
    }

    pub fn read_pointer(&self, address: u64) -> Result<u64, String> {
        self.read_unsigned(address, self.pointer_bytes as usize)
    }

    pub fn write_pointer(&mut self, address: u64, value: u64) -> Result<(), String> {
        self.write_unsigned(address, self.pointer_bytes as usize, value)
    }

    pub fn copy_bytes(&self, address: u64, size: usize) -> Result<Vec<u8>, String> {
        self.check_range(address, size)?;
        let at = address as usize;
        Ok(self.memory[at..at + size].to_vec())
    }

    pub fn write_bytes(&mut self, address: u64, bytes: &[u8]) -> Result<(), String> {
        self.ensure(address, bytes.len())?;
        let at = address as usize;
        self.memory[at..at + bytes.len()].copy_from_slice(bytes);
        Ok(())
    }

    /// `allocate`: bump over the flat memory (`0x10000000` cap).
    pub fn allocate(&mut self, size: usize) -> Result<u64, String> {
        let base = self.alloc_static(size)?;
        let actual = size.max(1);
        self.heap.insert(base, actual);
        Ok(base)
    }

    /// Untracked bump allocation: TS statics use `memory.allocate` directly
    /// and never enter `#heap`, so they stay out of `heap_state`.
    fn alloc_static(&mut self, size: usize) -> Result<u64, String> {
        if size > 0x1000_0000 {
            return Err("System V guest allocation exceeds supported size".to_string());
        }
        let actual = size.max(1);
        let base = self.memory.len() as u64;
        self.memory.resize((base + actual as u64) as usize, 0);
        Ok(base)
    }

    /// `free`: `None` is a no-op; unknown bases are errors.
    pub fn free(&mut self, address: Option<u64>) -> Result<(), String> {
        let Some(address) = address else {
            return Ok(());
        };
        if self.heap.remove(&address).is_none() {
            return Err("System V free of a non-live allocation".to_string());
        }
        Ok(())
    }

    /// `allocationSize`.
    pub fn allocation_size(&self, address: u64) -> Option<usize> {
        self.heap.get(&address).copied()
    }

    /// `heapState`: live (base, size) pairs, sorted by base.
    pub fn heap_state(&self) -> Vec<(u64, usize)> {
        let mut blocks: Vec<_> = self.heap.iter().map(|(base, size)| (*base, *size)).collect();
        blocks.sort_unstable();
        blocks
    }

    /// `restoreHeapState`: rebind saved blocks; each must be mapped.
    pub fn restore_heap_state(&mut self, blocks: &[(u64, usize)]) -> Result<(), String> {
        self.heap.clear();
        for (base, size) in blocks {
            self.check_range(*base, 1)?;
            self.heap.insert(*base, *size);
        }
        Ok(())
    }

    fn strings(&mut self, values: &[&str]) -> Result<u64, String> {
        let vector = self.alloc_static(values.len() * self.pointer_bytes as usize + self.pointer_bytes as usize)?;
        for (index, value) in values.iter().enumerate() {
            let mut bytes = value.as_bytes().to_vec();
            bytes.push(0);
            let address = self.alloc_static(bytes.len())?;
            self.write_bytes(address, &bytes)?;
            self.write_pointer(vector + (index as u64) * (self.pointer_bytes as u64), address)?;
        }
        Ok(vector)
    }

    /// `service`: register a function symbol (`versions` includes null,
    /// like TS `service(library, name, versions, ...)`).
    pub fn register_function(
        &mut self,
        library: &str,
        name: &str,
        versions: &[Option<&str>],
        support: ImportSupport,
    ) -> Result<u64, String> {
        let mut host_address = 0;
        for version in versions {
            host_address = self.register_one(library, name, *version, support)?;
        }
        Ok(host_address)
    }

    /// `unavailable`: register a not-implemented function; invoking its
    /// slot fails with `UnsupportedSystemVService` text (TS throw).
    pub fn register_unavailable(
        &mut self,
        library: &str,
        name: &str,
        version: Option<&str>,
    ) -> Result<u64, String> {
        self.register_one(library, name, version, ImportSupport::UnsupportedFunction)
    }

    fn register_one(
        &mut self,
        library: &str,
        name: &str,
        version: Option<&str>,
        support: ImportSupport,
    ) -> Result<u64, String> {
        let key = symbol_key(library, name, version);
        if self.symbols.contains_key(&key) {
            return Err(format!("Duplicate System V symbol {key}"));
        }
        let address = self.alloc_static(8)?;
        self.symbols.insert(
            key,
            SymbolEntry {
                coverage: ImportCoverage {
                    library: library.to_string(),
                    name: name.to_string(),
                    version: version.map(|value| value.to_string()),
                    support,
                    reached: 0,
                },
                address,
                is_host: true,
                byte_length: None,
            },
        );
        Ok(address)
    }

    /// `data`: register an existing guest data object (no allocation).
    pub fn register_data(
        &mut self,
        library: &str,
        name: &str,
        version: Option<&str>,
        address: u64,
        byte_length: usize,
    ) -> Result<(), String> {
        let key = symbol_key(library, name, version);
        if self.symbols.contains_key(&key) {
            return Err(format!("Duplicate System V data {key}"));
        }
        self.check_range(address, byte_length)?;
        self.symbols.insert(
            key,
            SymbolEntry {
                coverage: ImportCoverage {
                    library: library.to_string(),
                    name: name.to_string(),
                    version: version.map(|value| value.to_string()),
                    support: ImportSupport::Implemented,
                    reached: 0,
                },
                address,
                is_host: false,
                byte_length: Some(byte_length),
            },
        );
        Ok(())
    }

    /// `resolveAddress`.
    pub fn resolve_address(
        &self,
        library: &str,
        name: &str,
        version: Option<&str>,
    ) -> Option<u64> {
        self.symbols.get(&symbol_key(library, name, version)).map(|entry| entry.address)
    }

    /// `resolveSymbolSize`.
    pub fn resolve_symbol_size(
        &self,
        library: &str,
        name: &str,
        version: Option<&str>,
    ) -> Option<usize> {
        self.symbols.get(&symbol_key(library, name, version)).and_then(|entry| entry.byte_length)
    }

    /// Coverage snapshot (`coverage` getter).
    pub fn coverage(&self) -> Vec<ImportCoverage> {
        let mut coverage: Vec<_> = self.symbols.values().map(|entry| entry.coverage.clone()).collect();
        coverage.sort_by(|a, b| {
            a.library
                .cmp(&b.library)
                .then(a.name.cmp(&b.name))
                .then(a.version.cmp(&b.version))
        });
        coverage
    }

    /// Record one use of a host slot (`#function` reached counter).
    pub fn mark_reached(&mut self, library: &str, name: &str, version: Option<&str>) {
        if let Some(entry) = self.symbols.get_mut(&symbol_key(library, name, version)) {
            entry.coverage.reached += 1;
        }
    }

    /// `resolve` (runtime.ts): image exports first, then the service
    /// registry, then weak/self-export null, then the RTTI data
    /// reservation, then a not-implemented function fallback.
    pub fn resolve(
        &mut self,
        library: &str,
        name: &str,
        version: Option<&str>,
        weak: bool,
    ) -> Result<ImportResolution, String> {
        for image in &self.images {
            if library != "" && image.soname.as_deref() != Some(library) {
                continue;
            }
            if let Some(guest) = &image.guest_image {
                if let Some(export) = guest.exports.iter().find(|export| {
                    export.name == name && export.version == version.map(|v| v.to_string())
                }) {
                    return Ok(ImportResolution::Guest(export.address));
                }
            }
        }
        if let Some(entry) = self.symbols.get(&symbol_key(library, name, version)) {
            return Ok(if entry.is_host {
                ImportResolution::Host(entry.address)
            } else {
                ImportResolution::Guest(entry.address)
            });
        }
        // Unversioned lookup (empty library looks up by name+version).
        if library.is_empty() {
            let found = self
                .symbols
                .values()
                .find(|entry| {
                    entry.coverage.name == name && entry.coverage.version.as_deref() == version
                })
                .map(|entry| {
                    if entry.is_host {
                        ImportResolution::Host(entry.address)
                    } else {
                        ImportResolution::Guest(entry.address)
                    }
                });
            if let Some(found) = found {
                return Ok(found);
            }
        }
        let self_exported = self.images.iter().any(|image| {
            image
                .guest_image
                .as_ref()
                .is_some_and(|guest| guest.exports.iter().any(|export| export.name == name))
        });
        if weak || (library.is_empty() && self_exported) {
            return Ok(ImportResolution::Unresolved);
        }
        let is_data = name.starts_with("_ZTV") || name.starts_with("_ZTI");
        if is_data {
            // TS reserves 4096 bytes; readable while loading, none after.
            let address = self.alloc_static(4096)?;
            let key = symbol_key(library, name, version);
            self.symbols.insert(
                key,
                SymbolEntry {
                    coverage: ImportCoverage {
                        library: library.to_string(),
                        name: name.to_string(),
                        version: version.map(|value| value.to_string()),
                        support: ImportSupport::UnsupportedData,
                        reached: 0,
                    },
                    address,
                    is_host: false,
                    byte_length: None,
                },
            );
            return Ok(ImportResolution::Guest(address));
        }
        let record_key = symbol_key(library, name, version);
        if let Some(entry) = self.symbols.get(&record_key) {
            return Ok(if entry.is_host {
                ImportResolution::Host(entry.address)
            } else {
                ImportResolution::Guest(entry.address)
            });
        }
        let address = self.register_unavailable(library, name, version)?;
        Ok(ImportResolution::UnsupportedFunction(address))
    }

    /// `dependencies`: the six system libraries + loaded sonames.
    pub fn dependencies(&self) -> HashSet<String> {
        let mut dependencies: HashSet<String> =
            SYSTEM_V_LIBRARIES.iter().map(|name| name.to_string()).collect();
        for image in &self.images {
            if let Some(soname) = &image.soname {
                dependencies.insert(soname.clone());
            }
        }
        dependencies
    }

    pub fn lifecycle_trace(&self) -> &[LifecycleTrace] {
        &self.lifecycle_trace
    }

    pub fn images(&self) -> &[LifecycleImage] {
        &self.images
    }

    pub fn tls_blocks(&self) -> &[TlsBlock] {
        &self.tls
    }
}

impl ElfImportResolver for SystemVGuestRuntime {
    fn resolve(&self, library: &str, name: &str, version: Option<&str>) -> Option<u64> {
        if let Some(entry) = self.symbols.get(&symbol_key(library, name, version)) {
            return Some(entry.address);
        }
        self.images.iter().find_map(|image| {
            image.guest_image.as_ref().and_then(|guest| {
                if library != "" && image.soname.as_deref() != Some(library) {
                    None
                } else {
                    guest
                        .exports
                        .iter()
                        .find(|export| export.name == name && export.version == version.map(|v| v.to_string()))
                        .map(|export| export.address)
                }
            })
        })
    }

    fn symbol_size(&self, library: &str, name: &str, version: Option<&str>) -> Option<u64> {
        self.resolve_symbol_size(library, name, version).map(|size| size as u64)
    }
}

impl TlsBindings for SystemVGuestRuntime {
    fn current_module_id(&self) -> u64 {
        (self.tls.len() + 1) as u64
    }

    fn current_tp_offset(&self) -> Option<i64> {
        Some(0)
    }

    fn resolve_tls(
        &self,
        library: &str,
        name: &str,
        version: Option<&str>,
    ) -> Option<ElfTlsResolution> {
        for image in &self.images {
            if library != "" && image.soname.as_deref() != Some(library) {
                continue;
            }
            let Some(guest) = &image.guest_image else {
                continue;
            };
            let entry = guest.tls_exports.iter().find(|entry| {
                entry.name == name && entry.version == version.map(|v| v.to_string())
            })?;
            let block = self.tls.iter().find(|block| {
                block.module == image.module
                    && guest.module == image.module
            })?;
            return Some(ElfTlsResolution {
                module_id: block.module_id,
                thread_pointer_offset: (block.address as i64) - (self.thread_pointer as i64),
                offset: entry.offset,
            });
        }
        None
    }
}

impl SystemVGuestRuntime {
    /// `tlsAddress`: DTV-checked TLS slot address.
    pub fn tls_address(&self, module_id: u64, offset: u64) -> Result<u64, String> {
        let block = self
            .tls
            .iter()
            .find(|block| block.module_id == module_id)
            .ok_or_else(|| "System V TLS index outside loaded module block".to_string())?;
        if offset >= block.byte_length {
            return Err("System V TLS index outside loaded module block".to_string());
        }
        let dtv = self.read_pointer(self.thread_pointer + self.pointer_bytes as u64)?;
        let length = self.read_unsigned(dtv - 2 * self.pointer_bytes as u64, self.pointer_bytes as usize)?;
        if module_id > length {
            return Err("System V guest DTV has no requested module".to_string());
        }
        let address = self.read_pointer(dtv + module_id * 2 * self.pointer_bytes as u64)?;
        if address == 0 {
            return Err("System V guest DTV module is unallocated".to_string());
        }
        Ok(address + offset)
    }

    fn prepare_tls(&mut self, size: u64, alignment: u64) -> Result<(u64, u64), String> {
        let module_id = (self.tls.len() + 1) as u64;
        if module_id > 1024 {
            return Err("System V thread TLS module limit exceeded".to_string());
        }
        let alignment = if alignment == 0 { 1 } else { alignment };
        if alignment > 4096 {
            return Err("System V static TLS alignment exceeds the thread allocation".to_string());
        }
        let next = self.tls_used + size;
        let next = ((next + alignment - 1) / alignment) * alignment;
        if next > 0x10000 {
            return Err("System V static TLS exceeds thread allocation".to_string());
        }
        Ok((module_id, self.thread_pointer - next))
    }

    /// `load`: inspect → TLS reserve → eager `loadElf` → install template.
    /// Dependencies come from [`SystemVGuestRuntime::dependencies`].
    pub fn load(&mut self, bytes: &[u8], module: &str, load_bias: u64) -> Result<usize, String> {
        if self.loading {
            return Err("System V recursive image loading is unsupported".to_string());
        }
        let dependencies = self.dependencies();
        let inspection = inspect_elf(bytes)?;
        let tls_size = inspection
            .segments
            .iter()
            .find(|segment| segment.typ == 7)
            .map(|segment| segment.memory_size)
            .unwrap_or(0);
        let tls_alignment = inspection
            .segments
            .iter()
            .find(|segment| segment.typ == 7)
            .map(|segment| segment.alignment)
            .unwrap_or(1);
        let (module_id, block) = if tls_size == 0 {
            (0, 0)
        } else {
            self.prepare_tls(tls_size, tls_alignment)?
        };
        self.loading = true;
        let loaded = {
            let options = ElfLoadOptions {
                module: module.to_string(),
                load_bias,
                pointer_bytes: self.pointer_bytes,
                dependencies,
                resolver: Some(&*self),
                tls: Some(&*self),
            };
            load_elf(bytes, &options, None)
        };
        self.loading = false;
        let image = loaded?;
        self.image_ranges.push((image.base, image.byte_length));
        if let Some(template) = &image.tls {
            self.write_bytes(block, &template.initialized)?;
            self.write_pointer(
                self.dtv + module_id * 2 * self.pointer_bytes as u64,
                block,
            )?;
            self.write_unsigned(self.dtv, self.pointer_bytes as usize, module_id + 1)?;
            self.tls.push(TlsBlock {
                module: module.to_string(),
                module_id,
                address: block,
                byte_length: tls_size,
            });
            self.tls_used = self.thread_pointer - block;
        }
        self.images.push(LifecycleImage {
            module: module.to_string(),
            soname: image.soname.clone(),
            state: ImageState::Loaded,
            preinitializers: image.preinitializers.clone(),
            initializers: image.initializers.clone(),
            finalizers: image.finalizers.clone(),
            needed_libraries: image.needed_libraries.clone(),
            guest_image: Some(image),
        });
        Ok(self.images.len() - 1)
    }

    /// Register a synthetic image without loading (tests / host images).
    pub fn add_synthetic_image(
        &mut self,
        module: &str,
        soname: Option<&str>,
        initializers: &[u64],
        finalizers: &[u64],
    ) -> usize {
        self.images.push(LifecycleImage {
            module: module.to_string(),
            soname: soname.map(|value| value.to_string()),
            state: ImageState::Loaded,
            preinitializers: Vec::new(),
            initializers: initializers.to_vec(),
            finalizers: finalizers.to_vec(),
            needed_libraries: Vec::new(),
            guest_image: None,
        });
        self.images.len() - 1
    }

    /// `initialize`: preinitializers, dependencies, initializers.
    pub fn initialize(
        &mut self,
        index: usize,
        instruction_budget: u32,
        invoker: &mut dyn SystemVInvoker,
    ) -> Result<(), String> {
        let state = self
            .images
            .get(index)
            .map(|image| image.state)
            .ok_or_else(|| "System V image is not loaded in this process".to_string())?;
        match state {
            ImageState::Initialized | ImageState::Initializing => return Ok(()),
            ImageState::Loaded => {}
            other => {
                return Err(format!(
                    "Cannot initialize System V image in state {}",
                    other.name()
                ));
            }
        }
        self.instruction_budget = instruction_budget;
        self.images[index].state = ImageState::Initializing;
        let preinitializers = self.images[index].preinitializers.clone();
        let dependencies = self.images[index].needed_libraries.clone();
        let initializers = self.images[index].initializers.clone();
        let result = self
            .run_initializers(index, &preinitializers, invoker)
            .and_then(|_| self.initialize_dependencies(&dependencies, instruction_budget, invoker))
            .and_then(|_| self.run_initializers(index, &initializers, invoker));
        match result {
            Ok(()) => {
                self.images[index].state = ImageState::Initialized;
                Ok(())
            }
            Err(error) => {
                self.images[index].state = ImageState::Failed;
                Err(error)
            }
        }
    }

    fn initialize_dependencies(
        &mut self,
        dependencies: &[String],
        budget: u32,
        invoker: &mut dyn SystemVInvoker,
    ) -> Result<(), String> {
        for dependency in dependencies {
            if let Some(index) = self
                .images
                .iter()
                .position(|image| image.soname.as_deref() == Some(dependency.as_str()))
            {
                self.initialize(index, budget, invoker)?;
            }
        }
        Ok(())
    }

    fn run_initializers(
        &mut self,
        index: usize,
        targets: &[u64],
        invoker: &mut dyn SystemVInvoker,
    ) -> Result<(), String> {
        for target in targets {
            let arguments = vec![
                GuestCallValue::Int32(self.argc as i32),
                pointer_value(self.argv_address),
                pointer_value(self.envp_address),
            ];
            invoker.guest_call(*target, &arguments)?;
            let module = self.images[index].module.clone();
            self.lifecycle_trace.push(LifecycleTrace {
                module,
                phase: "initialize",
                target: *target,
            });
        }
        Ok(())
    }

    /// `finalize`: image finalizers (in listed order).
    pub fn finalize(
        &mut self,
        index: usize,
        instruction_budget: u32,
        invoker: &mut dyn SystemVInvoker,
    ) -> Result<(), String> {
        let state = self
            .images
            .get(index)
            .map(|image| image.state)
            .ok_or_else(|| "System V image is not loaded in this process".to_string())?;
        if state == ImageState::Finalized {
            return Ok(());
        }
        if state != ImageState::Initialized {
            return Err("Only an initialized System V image can finalize".to_string());
        }
        self.instruction_budget = instruction_budget;
        self.images[index].state = ImageState::Finalizing;
        let finalizers = self.images[index].finalizers.clone();
        for target in finalizers {
            invoker.guest_call(target, &[])?;
            let module = self.images[index].module.clone();
            self.lifecycle_trace.push(LifecycleTrace {
                module,
                phase: "finalize",
                target,
            });
        }
        self.images[index].state = ImageState::Finalized;
        Ok(())
    }

    /// `registerDestructor` (`__cxa_atexit` backend).
    /// The TS executable check needs the process mapping; here the
    /// target must lie in runtime memory or a loaded image range.
    pub fn register_destructor(
        &mut self,
        target: u64,
        argument: Option<u64>,
        dso: Option<u64>,
    ) -> Result<(), String> {
        if !self.is_mapped(target) {
            return Err("System V destructor target is not mapped".to_string());
        }
        self.destructors.push(Destructor {
            target,
            argument,
            dso,
            called: false,
        });
        Ok(())
    }

    fn is_mapped(&self, address: u64) -> bool {
        (address as usize) < self.memory.len()
            || self.image_ranges.iter().any(|(base, length)| {
                address >= *base && address < base + length
            })
    }

    /// `finalizeDestructors` (`__cxa_finalize` backend, LIFO).
    pub fn finalize_destructors(
        &mut self,
        dso: Option<u64>,
        invoker: &mut dyn SystemVInvoker,
    ) -> Result<(), String> {
        loop {
            let position = self
                .destructors
                .iter()
                .rposition(|entry| !entry.called && (dso.is_none() || entry.dso == dso));
            let Some(position) = position else {
                return Ok(());
            };
            let (target, argument) = {
                let entry = &mut self.destructors[position];
                entry.called = true;
                (entry.target, entry.argument)
            };
            let arguments = vec![GuestCallValue::Pointer(argument.map(quark_guest_address))];
            invoker.guest_call(target, &arguments)?;
        }
    }

    /// Current instruction budget (set by initialize/finalize).
    pub fn instruction_budget(&self) -> u32 {
        self.instruction_budget
    }
}

fn pointer_value(offset: u64) -> GuestCallValue {
    GuestCallValue::Pointer(Some(quark_guest_address(offset)))
}

fn quark_guest_address(offset: u64) -> quake_contracts::execution::GuestAddress {
    quake_contracts::execution::GuestAddress {
        address_space: "system-v".to_string(),
        byte_offset: offset as i64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::execution::{GuestCallResult, GuestCallValue};

    struct RecordingInvoker {
        calls: Vec<(u64, Vec<GuestCallValue>)>,
    }

    impl SystemVInvoker for RecordingInvoker {
        fn guest_call(
            &mut self,
            target: u64,
            arguments: &[GuestCallValue],
        ) -> Result<GuestCallResult, String> {
            self.calls.push((target, arguments.to_vec()));
            Ok(GuestCallResult::Void)
        }
    }

    fn runtime() -> SystemVGuestRuntime {
        SystemVGuestRuntime::new(8, &["guest", "-v"], &["A=1"], SystemVCapabilities::none())
            .unwrap()
    }

    #[test]
    fn thread_pointer_and_dtv_setup() {
        let runtime = runtime();
        let thread_pointer = runtime.thread_pointer();
        // TCB self pointer and DTV pointer mirror runtime.ts.
        assert_eq!(runtime.read_pointer(thread_pointer).unwrap(), thread_pointer);
        assert_eq!(
            runtime.read_pointer(thread_pointer + 16).unwrap(),
            thread_pointer
        );
        let dtv = runtime.read_pointer(thread_pointer + 8).unwrap();
        assert_eq!(runtime.read_unsigned(dtv - 16, 8).unwrap(), 1024);
        assert_eq!(runtime.read_unsigned(dtv, 8).unwrap(), 1);
        let abi = runtime.native_abi();
        assert_eq!(abi.pointer_bytes, 8);
        assert_eq!(runtime.errno(), 0);
    }

    #[test]
    fn heap_and_errno() {
        let mut runtime = runtime();
        let base = runtime.allocate(16).unwrap();
        assert_eq!(runtime.allocation_size(base), Some(16));
        runtime.write_u32(base, 0xdead_beef).unwrap();
        assert_eq!(runtime.read_u32(base).unwrap(), 0xdead_beef);
        assert_eq!(runtime.heap_state().len(), 1);
        runtime.free(Some(base)).unwrap();
        assert_eq!(runtime.allocation_size(base), None);
        assert!(runtime.free(Some(base)).is_err());
        runtime.free(None).unwrap();
        runtime.set_errno(39).unwrap();
        assert_eq!(runtime.errno(), 39);
        assert!(runtime.allocate(0x1000_0001).is_err());
    }

    #[test]
    fn resolve_prefers_service_then_weak_then_reservation() {
        let mut runtime = runtime();
        runtime
            .register_function("libc.so.6", "malloc", &[Some("GLIBC_2.2.5"), None], ImportSupport::Implemented)
            .unwrap();
        assert!(matches!(
            SystemVGuestRuntime::resolve(&mut runtime, "libc.so.6", "malloc", Some("GLIBC_2.2.5"), false),
            Ok(ImportResolution::Host(_))
        ));
        assert_eq!(
            SystemVGuestRuntime::resolve(&mut runtime, "libc.so.6", "missing", None, true),
            Ok(ImportResolution::Unresolved)
        );
        assert!(matches!(
            SystemVGuestRuntime::resolve(&mut runtime, "libc.so.6", "missing", None, false),
            Ok(ImportResolution::UnsupportedFunction(_))
        ));
        assert!(matches!(
            SystemVGuestRuntime::resolve(&mut runtime, "libstdc++.so.6", "_ZTVFoo", Some("GLIBCXX_3.4"), false),
            Ok(ImportResolution::Guest(_))
        ));
        let coverage = runtime.coverage();
        assert!(coverage
            .iter()
            .any(|entry| entry.name == "malloc" && entry.support == ImportSupport::Implemented));
    }

    #[test]
    fn lifecycle_orders_initializers_and_traces() {
        let mut runtime = runtime();
        let index = runtime.add_synthetic_image("libtest", Some("libtest.so"), &[0x100, 0x200], &[0x300]);
        let mut invoker = RecordingInvoker { calls: Vec::new() };
        runtime.initialize(index, 50_000, &mut invoker).unwrap();
        assert_eq!(runtime.images()[index].state, ImageState::Initialized);
        assert_eq!(invoker.calls.len(), 2);
        // Initializer argc is the process argv count (2), not needed count.
        match &invoker.calls[0].1[0] {
            GuestCallValue::Int32(value) => assert_eq!(*value, 2),
            other => panic!("unexpected argc {other:?}"),
        }
        assert_eq!(runtime.lifecycle_trace().len(), 2);
        runtime.finalize(index, 50_000, &mut invoker).unwrap();
        assert_eq!(runtime.images()[index].state, ImageState::Finalized);
        assert_eq!(runtime.lifecycle_trace().len(), 3);
        // Re-finalize is a no-op; re-initialize after finalize fails.
        runtime.finalize(index, 50_000, &mut invoker).unwrap();
        assert!(runtime.initialize(index, 50_000, &mut invoker).is_err());
    }

    #[test]
    fn destructors_run_lifo_with_dso_filter() {
        let mut runtime = runtime();
        let first = runtime.allocate(8).unwrap();
        let second = runtime.allocate(8).unwrap();
        runtime.register_destructor(first, Some(11), Some(99)).unwrap();
        runtime.register_destructor(second, None, Some(99)).unwrap();
        assert!(runtime.register_destructor(0xffff_ffff, None, None).is_err());
        let mut invoker = RecordingInvoker { calls: Vec::new() };
        runtime.finalize_destructors(Some(123), &mut invoker).unwrap();
        assert!(invoker.calls.is_empty());
        runtime.finalize_destructors(Some(99), &mut invoker).unwrap();
        assert_eq!(invoker.calls.len(), 2);
        assert_eq!(invoker.calls[0].0, second);
        assert_eq!(invoker.calls[1].0, first);
    }

    #[test]
    fn dependencies_cover_system_libraries() {
        let runtime = runtime();
        let dependencies = runtime.dependencies();
        assert_eq!(dependencies.len(), 6);
        assert!(dependencies.contains("libc.so.6"));
        assert!(dependencies.contains("libstdc++.so.6"));
    }

    fn elf_with_tls() -> Vec<u8> {
        // ET_DYN ELF64: PT_LOAD (whole file) + PT_TLS (8 bytes, memsz 16).
        let mut bytes = vec![0u8; 1024];
        bytes[0] = 0x7f;
        bytes[1] = b'E';
        bytes[2] = b'L';
        bytes[3] = b'F';
        bytes[4] = 2;
        bytes[5] = 1;
        bytes[6] = 1;
        bytes[16..18].copy_from_slice(&3u16.to_le_bytes());
        bytes[18..20].copy_from_slice(&62u16.to_le_bytes());
        bytes[20..24].copy_from_slice(&1u32.to_le_bytes()); // e_version
        bytes[32..40].copy_from_slice(&64u64.to_le_bytes());
        bytes[52..54].copy_from_slice(&64u16.to_le_bytes());
        bytes[54..56].copy_from_slice(&56u16.to_le_bytes());
        bytes[56..58].copy_from_slice(&2u16.to_le_bytes());
        let ph_load = 64;
        bytes[ph_load..ph_load + 4].copy_from_slice(&1u32.to_le_bytes());
        bytes[ph_load + 4..ph_load + 8].copy_from_slice(&5u32.to_le_bytes());
        bytes[ph_load + 32..ph_load + 40].copy_from_slice(&1024u64.to_le_bytes());
        bytes[ph_load + 40..ph_load + 48].copy_from_slice(&1024u64.to_le_bytes());
        bytes[ph_load + 48..ph_load + 56].copy_from_slice(&4096u64.to_le_bytes());
        let ph_tls = 64 + 56;
        bytes[ph_tls..ph_tls + 4].copy_from_slice(&7u32.to_le_bytes());
        bytes[ph_tls + 4..ph_tls + 8].copy_from_slice(&6u32.to_le_bytes());
        bytes[ph_tls + 8..ph_tls + 16].copy_from_slice(&512u64.to_le_bytes());
        bytes[ph_tls + 16..ph_tls + 24].copy_from_slice(&0x200u64.to_le_bytes());
        bytes[ph_tls + 24..ph_tls + 32].copy_from_slice(&0x200u64.to_le_bytes());
        bytes[ph_tls + 32..ph_tls + 40].copy_from_slice(&8u64.to_le_bytes());
        bytes[ph_tls + 40..ph_tls + 48].copy_from_slice(&16u64.to_le_bytes());
        bytes[ph_tls + 48..ph_tls + 56].copy_from_slice(&16u64.to_le_bytes());
        bytes[512..520].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        bytes
    }

    #[test]
    fn load_installs_tls_template_and_dtv() {
        let mut runtime = runtime();
        let bytes = elf_with_tls();
        let index = runtime.load(&bytes, "libtls", 0x1000_0000).unwrap();
        assert_eq!(runtime.images()[index].state, ImageState::Loaded);
        let blocks = runtime.tls_blocks();
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].module_id, 1);
        let block_address = blocks[0].address;
        assert_eq!(runtime.read_u32(block_address).unwrap(), 0x0403_0201);
        let slot = runtime.tls_address(1, 4).unwrap();
        assert_eq!(slot, block_address + 4);
        assert!(runtime.tls_address(1, 16).is_err());
        assert!(runtime.tls_address(2, 0).is_err());
        // DTV length was bumped to 2 (moduleId + 1).
        let dtv = runtime.read_pointer(runtime.thread_pointer() + 8).unwrap();
        assert_eq!(runtime.read_unsigned(dtv, 8).unwrap(), 2);
        assert_eq!(runtime.read_pointer(dtv + 16).unwrap(), block_address);
    }
}
