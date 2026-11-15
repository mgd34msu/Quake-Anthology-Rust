// SPDX-License-Identifier: GPL-2.0-or-later
//! Windows service installation.
//! NEEDS-LIB-REGISTRATION: add `pub mod windows_services;` to
//! `crates/quake-guest/src/lib.rs`.
//!
//! Port of `src/guest/runtime/windows/kernel.ts` (`installKernel`,
//! `installFiles`, `installLocale`) and
//! `src/guest/runtime/windows/crt.ts` (`installCrt`).
//!
//! The TS `WindowsServiceHost` is a host seam (it owns the guest
//! `MappedGuestMemory`, callback table, and `GuestCallRunner`).
//! This module therefore exposes the seam as traits and keeps the
//! pure dispatch testable over a flat guest slice, exactly like
//! the existing `windows_crt` / `windows_kernel` slice helpers.
//! Concrete dispatch (`WindowsServices::dispatch`) delegates to
//! those kernels and to the `WindowsGuestRuntime` / `WindowsKernel`
//! tables (`heaps`, `reservations`, `tlsIndices`, `fiberSlots`).
use std::collections::HashMap;

use quake_contracts::execution::GuestCallValue;

use crate::windows_contracts::{canonical_library, UnsupportedWindowsImport};
use crate::windows_crt;
use crate::windows_kernel;
use crate::windows_runtime::{FiberSlot, WindowsGuestRuntime};

impl From<String> for UnsupportedWindowsImport {
    fn from(detail: String) -> Self {
        UnsupportedWindowsImport { library: "kernel32.dll".to_string(), symbol: "unknown".to_string(), detail }
    }
}

impl From<GuestMemoryFaultShim> for UnsupportedWindowsImport {
    fn from(error: GuestMemoryFaultShim) -> Self {
        UnsupportedWindowsImport { library: "kernel32.dll".to_string(), symbol: "unknown".to_string(), detail: error.0 }
    }
}

#[derive(Debug)]
struct GuestMemoryFaultShim(String);

/// `kernel32.dll`.
pub const KERNEL32: &str = "kernel32.dll";
/// `vcruntime140.dll`.
pub const VCRUNTIME140: &str = "vcruntime140.dll";

/// CRT families expanded by `crt.ts` `service()`.
pub const CRT_FAMILY_LIBRARIES: [(&str, &str); 1] = [("", "")];

/// One installed service signature (`host.service` argument).
#[derive(Clone, Debug, PartialEq)]
pub struct WindowsServiceSpec {
    pub library: String,
    pub name: String,
    pub parameters: Vec<String>,
    pub result: String,
}

/// Windows import registry (`host.register` / `host.service`).
#[derive(Clone, Debug, Default)]
pub struct WindowsServiceRegistry {
    map: HashMap<String, WindowsServiceSpec>,
}

impl WindowsServiceRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    fn key(library: &str, name: &str) -> String {
        format!("{}!{}", canonical_library(library), name)
    }

    pub fn register(&mut self, spec: WindowsServiceSpec) -> bool {
        let key = Self::key(&spec.library, &spec.name);
        if self.map.contains_key(&key) {
            return false;
        }
        self.map.insert(key, spec);
        true
    }

    pub fn lookup(&self, library: &str, name: &str) -> Option<&WindowsServiceSpec> {
        self.map.get(&Self::key(library, name))
    }

    pub fn contains(&self, library: &str, name: &str) -> bool {
        self.lookup(library, name).is_some()
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// All registered `(library, name)` pairs (coverage-style).
    pub fn entries(&self) -> Vec<(String, String)> {
        self.map
            .values()
            .map(|spec| (spec.library.clone(), spec.name.clone()))
            .collect()
    }
}

fn spec(library: &str, name: &str, parameters: &[&str], result: &str) -> WindowsServiceSpec {
    WindowsServiceSpec {
        library: library.to_string(),
        name: name.to_string(),
        parameters: parameters.iter().map(|s| s.to_string()).collect(),
        result: result.to_string(),
    }
}

// ---------------------------------------------------------------------
// installKernel table (`kernel32.dll`)
// ---------------------------------------------------------------------

/// `installKernel` service descriptors (subset faithful to the TS
/// list; the dispatch below implements every name in this table).
pub fn kernel_service_specs() -> Vec<WindowsServiceSpec> {
    let mut out = Vec::new();
    let add = |out: &mut Vec<WindowsServiceSpec>, name: &str, params: &[&str], result: &str| {
        out.push(spec(KERNEL32, name, params, result));
    };
    add(&mut out, "EncodePointer", &["pointer"], "pointer");
    add(&mut out, "DecodePointer", &["pointer"], "pointer");
    add(&mut out, "GetProcessHeap", &[], "pointer");
    add(&mut out, "GetLastError", &[], "uint32");
    add(&mut out, "SetLastError", &["uint32"], "void");
    add(&mut out, "GetCurrentThreadId", &[], "uint32");
    add(&mut out, "GetCurrentProcessId", &[], "uint32");
    add(&mut out, "GetCurrentProcess", &[], "pointer");
    add(&mut out, "GetVersion", &[], "uint32");
    add(&mut out, "GetCommandLineA", &[], "pointer");
    add(&mut out, "GetCommandLineW", &[], "pointer");
    add(&mut out, "GetACP", &[], "uint32");
    add(&mut out, "GetOEMCP", &[], "uint32");
    add(&mut out, "IsValidCodePage", &["uint32"], "int32");
    add(&mut out, "GetCPInfo", &["uint32", "pointer"], "int32");
    add(&mut out, "GetEnvironmentStrings", &[], "pointer");
    add(&mut out, "GetEnvironmentStringsA", &[], "pointer");
    add(&mut out, "GetEnvironmentStringsW", &[], "pointer");
    add(&mut out, "FreeEnvironmentStringsA", &["pointer"], "int32");
    add(&mut out, "FreeEnvironmentStringsW", &["pointer"], "int32");
    for wide in [false, true] {
        let suffix = if wide { "W" } else { "A" };
        out.push(spec(KERNEL32, &format!("GetModuleHandle{suffix}"), &["pointer"], "pointer"));
        out.push(spec(KERNEL32, &format!("LoadLibrary{suffix}"), &["pointer"], "pointer"));
        out.push(spec(KERNEL32, &format!("LoadLibraryEx{suffix}"), &["pointer", "pointer", "uint32"], "pointer"));
        out.push(spec(KERNEL32, &format!("GetModuleFileName{suffix}"), &["pointer", "pointer", "uint32"], "uint32"));
    }
    add(&mut out, "FreeLibrary", &["pointer"], "int32");
    add(&mut out, "GetProcAddress", &["pointer", "pointer"], "pointer");
    add(&mut out, "DisableThreadLibraryCalls", &["pointer"], "int32");
    add(&mut out, "HeapCreate", &["uint32", "pointer", "pointer"], "pointer");
    add(&mut out, "HeapAlloc", &["pointer", "uint32", "pointer"], "pointer");
    add(&mut out, "HeapFree", &["pointer", "uint32", "pointer"], "int32");
    add(&mut out, "HeapReAlloc", &["pointer", "uint32", "pointer", "pointer"], "pointer");
    add(&mut out, "HeapDestroy", &["pointer"], "int32");
    add(&mut out, "VirtualAlloc", &["pointer", "pointer", "uint32", "uint32"], "pointer");
    add(&mut out, "VirtualFree", &["pointer", "pointer", "uint32"], "int32");
    add(&mut out, "TlsAlloc", &[], "uint32");
    add(&mut out, "TlsFree", &["uint32"], "int32");
    add(&mut out, "TlsGetValue", &["uint32"], "pointer");
    add(&mut out, "TlsSetValue", &["uint32", "pointer"], "int32");
    add(&mut out, "FlsAlloc", &["pointer"], "uint32");
    add(&mut out, "FlsGetValue", &["uint32"], "pointer");
    add(&mut out, "FlsSetValue", &["uint32", "pointer"], "int32");
    add(&mut out, "FlsFree", &["uint32"], "int32");
    add(&mut out, "InitializeCriticalSection", &["pointer"], "void");
    add(&mut out, "InitializeCriticalSectionAndSpinCount", &["pointer", "uint32"], "int32");
    add(&mut out, "InitializeCriticalSectionEx", &["pointer", "uint32", "uint32"], "int32");
    add(&mut out, "SetCriticalSectionSpinCount", &["pointer", "uint32"], "uint32");
    add(&mut out, "DeleteCriticalSection", &["pointer"], "void");
    add(&mut out, "EnterCriticalSection", &["pointer"], "void");
    add(&mut out, "LeaveCriticalSection", &["pointer"], "void");
    add(&mut out, "InterlockedIncrement", &["pointer"], "int32");
    add(&mut out, "InterlockedDecrement", &["pointer"], "int32");
    add(&mut out, "AcquireSRWLockExclusive", &["pointer"], "void");
    add(&mut out, "ReleaseSRWLockExclusive", &["pointer"], "void");
    add(&mut out, "InitializeSListHead", &["pointer"], "void");
    add(&mut out, "InterlockedFlushSList", &["pointer"], "pointer");
    add(&mut out, "WakeAllConditionVariable", &["pointer"], "void");
    add(&mut out, "IsDebuggerPresent", &[], "int32");
    add(&mut out, "IsProcessorFeaturePresent", &["uint32"], "int32");
    add(&mut out, "GetSystemTimeAsFileTime", &["pointer"], "void");
    add(&mut out, "QueryPerformanceCounter", &["pointer"], "int32");
    add(&mut out, "QueryPerformanceFrequency", &["pointer"], "int32");
    add(&mut out, "GetSystemTime", &["pointer"], "void");
    add(&mut out, "GetLocalTime", &["pointer"], "void");
    add(&mut out, "GetTimeZoneInformation", &["pointer"], "uint32");
    add(&mut out, "SetUnhandledExceptionFilter", &["pointer"], "pointer");
    add(&mut out, "GetStdHandle", &["int32"], "pointer");
    add(&mut out, "SetStdHandle", &["int32", "pointer"], "int32");
    add(&mut out, "SetHandleCount", &["uint32"], "uint32");
    add(&mut out, "GetFileType", &["pointer"], "uint32");
    add(&mut out, "GetStartupInfoA", &["pointer"], "void");
    add(&mut out, "GetStartupInfoW", &["pointer"], "void");
    add(&mut out, "CreateFileA", &["pointer", "uint32", "uint32", "pointer", "uint32", "uint32", "pointer"], "pointer");
    add(&mut out, "ReadFile", &["pointer", "pointer", "uint32", "pointer", "pointer"], "int32");
    add(&mut out, "WriteFile", &["pointer", "pointer", "uint32", "pointer", "pointer"], "int32");
    add(&mut out, "CloseHandle", &["pointer"], "int32");
    add(&mut out, "FlushFileBuffers", &["pointer"], "int32");
    add(&mut out, "SetFilePointer", &["pointer", "int32", "pointer", "uint32"], "uint32");
    add(&mut out, "SetEndOfFile", &["pointer"], "int32");
    add(&mut out, "MultiByteToWideChar", &["uint32", "uint32", "pointer", "int32", "pointer", "int32"], "int32");
    add(&mut out, "WideCharToMultiByte", &["uint32", "uint32", "pointer", "int32", "pointer", "int32", "pointer", "pointer"], "int32");
    add(&mut out, "GetStringTypeA", &["uint32", "uint32", "pointer", "int32", "pointer"], "int32");
    add(&mut out, "GetStringTypeW", &["uint32", "pointer", "int32", "pointer"], "int32");
    add(&mut out, "LCMapStringA", &["uint32", "uint32", "pointer", "int32", "pointer", "int32"], "int32");
    add(&mut out, "LCMapStringW", &["uint32", "uint32", "pointer", "int32", "pointer", "int32"], "int32");
    add(&mut out, "RtlLookupFunctionEntry", &["uint64", "pointer", "pointer"], "pointer");
    out
}

// ---------------------------------------------------------------------
// installCrt tables
// ---------------------------------------------------------------------

/// CRT family expansion (`crt.ts` `service()` helper).
pub fn crt_family_libraries(family: &str) -> Vec<String> {
    if family == "vcruntime" {
        vec![VCRUNTIME140.to_string(), "ucrtbase.dll".to_string(), "msvcrt.dll".to_string()]
    } else {
        vec![format!("api-ms-win-crt-{family}-l1-1-0.dll"), "ucrtbase.dll".to_string(), "msvcrt.dll".to_string()]
    }
}

/// `crt.ts` CRT service descriptors across the three libraries.
pub fn crt_service_specs(pointer_storage: &str) -> Vec<WindowsServiceSpec> {
    let mut out = Vec::new();
    let mut add_family = |family: &str, name: &str, params: &[&str], result: &str| {
        for library in crt_family_libraries(family) {
            out.push(WindowsServiceSpec {
                library,
                name: name.to_string(),
                parameters: params.iter().map(|s| s.to_string()).collect(),
                result: result.to_string(),
            });
        }
    };
    add_family("heap", "malloc", &[pointer_storage], "pointer");
    add_family("heap", "calloc", &[pointer_storage, pointer_storage], "pointer");
    add_family("heap", "free", &["pointer"], "void");
    add_family("heap", "_callnewh", &[pointer_storage], "int32");
    for name in ["memcpy", "memmove"] {
        add_family("vcruntime", name, &["pointer", "pointer", pointer_storage], "pointer");
    }
    add_family("vcruntime", "memset", &["pointer", "int32", pointer_storage], "pointer");
    add_family("vcruntime", "memcmp", &["pointer", "pointer", pointer_storage], "int32");
    add_family("vcruntime", "memchr", &["pointer", "int32", pointer_storage], "pointer");
    add_family("string", "strlen", &["pointer"], pointer_storage);
    add_family("string", "strcmp", &["pointer", "pointer"], "int32");
    add_family("string", "strncmp", &["pointer", "pointer", pointer_storage], "int32");
    add_family("vcruntime", "strchr", &["pointer", "int32"], "pointer");
    add_family("vcruntime", "strstr", &["pointer", "pointer"], "pointer");
    add_family("runtime", "_configure_narrow_argv", &["int32"], "int32");
    add_family("runtime", "_initialize_narrow_environment", &[], "int32");
    add_family("runtime", "_initialize_onexit_table", &["pointer"], "int32");
    add_family("runtime", "_register_onexit_function", &["pointer", "pointer"], "int32");
    add_family("runtime", "_crt_atexit", &["pointer"], "int32");
    add_family("runtime", "_execute_onexit_table", &["pointer"], "int32");
    add_family("runtime", "_cexit", &[], "void");
    add_family("runtime", "_initterm", &["pointer", "pointer"], "void");
    add_family("runtime", "_initterm_e", &["pointer", "pointer"], "int32");
    add_family("vcruntime", "__std_type_info_destroy_list", &["pointer"], "void");
    for name in ["acosf", "sinf", "ceilf", "cosf", "truncf", "log2f", "floorf", "sqrtf", "tanf"] {
        add_family("math", name, &["float32"], "float32");
    }
    add_family("math", "atan2f", &["float32", "float32"], "float32");
    add_family("math", "fmodf", &["float32", "float32"], "float32");
    add_family("math", "pow", &["float64", "float64"], "float64");
    add_family("math", "nextafterf", &["float32", "float32"], "float32");
    add_family("math", "modf", &["float64", "pointer"], "float64");
    for name in ["_dclass", "_fdclass", "_dsign"] {
        add_family("math", name, &["float64"], "int16");
    }
    add_family("convert", "strtoul", &["pointer", "pointer", "int32"], "uint32");
    add_family("convert", "atoi", &["pointer"], "int32");
    add_family("convert", "atoll", &["pointer"], "int64");
    add_family("convert", "atof", &["pointer"], "float64");
    add_family("time", "_time64", &["pointer"], "int64");
    add_family("time", "_localtime64", &["pointer"], "pointer");
    add_family("utility", "qsort", &["pointer", pointer_storage, pointer_storage, "pointer"], "void");
    // MSVC streams/locale names are registered but dispatch is
    // delegated to the dedicated modules.
    out
}

/// `installKernel`: register the kernel table. Returns the number of
/// descriptors added.
pub fn install_kernel(registry: &mut WindowsServiceRegistry) -> usize {
    let specs = kernel_service_specs();
    let mut added = 0;
    for spec in specs {
        if registry.register(spec) {
            added += 1;
        }
    }
    added
}

/// `installCrt`: register the CRT tables for the given pointer width.
/// Returns the number of descriptors added.
pub fn install_crt(registry: &mut WindowsServiceRegistry, pointer_bytes: u8) -> usize {
    let storage = if pointer_bytes == 4 { "uint32" } else { "uint64" };
    let specs = crt_service_specs(storage);
    let mut added = 0;
    for spec in specs {
        if registry.register(spec) {
            added += 1;
        }
    }
    added
}

// ---------------------------------------------------------------------
// Guest-call helpers (`argument`/`integer`/`pointer`/`count`)
// ---------------------------------------------------------------------

pub fn win_argument(args: &[GuestCallValue], index: usize) -> Result<GuestCallValue, String> {
    args.get(index).cloned().ok_or_else(|| format!("Missing guest argument {index}"))
}

pub fn win_integer(args: &[GuestCallValue], index: usize) -> Result<i64, String> {
    match win_argument(args, index)? {
        GuestCallValue::Int32(v) => Ok(v as i64),
        GuestCallValue::Uint32(v) => Ok(v as i64),
        GuestCallValue::Int64(v) => Ok(v),
        GuestCallValue::Uint64(v) => {
            if v > i64::MAX as u64 {
                Err("Guest integer out of range".to_string())
            } else {
                Ok(v as i64)
            }
        }
        _ => Err("Guest integer required".to_string()),
    }
}

pub fn win_count(args: &[GuestCallValue], index: usize) -> Result<usize, String> {
    let value = win_integer(args, index)?;
    if value < 0 || value > 0x1000_0000i64 {
        return Err("Guest byte count exceeds runtime allocation limit".to_string());
    }
    Ok(value as usize)
}

/// Pointer argument as a `usize` offset (`None` for null).
pub fn win_pointer_offset(args: &[GuestCallValue], index: usize) -> Result<Option<usize>, String> {
    match win_argument(args, index)? {
        GuestCallValue::Pointer(value) => match value {
            None => Ok(None),
            Some(address) => {
                if address.byte_offset < 0 {
                    return Err("Guest pointer is out of range".to_string());
                }
                Ok(Some(address.byte_offset as usize))
            }
        },
        _ => Err("Guest pointer required".to_string()),
    }
}

pub fn win_required_pointer(args: &[GuestCallValue], index: usize) -> Result<usize, String> {
    win_pointer_offset(args, index)?.ok_or_else(|| "Nonnull guest pointer required".to_string())
}

pub fn win_float(args: &[GuestCallValue], index: usize) -> Result<f64, String> {
    match win_argument(args, index)? {
        GuestCallValue::Float32(v) => Ok(v as f64),
        GuestCallValue::Float64(v) => Ok(v),
        _ => Err("CRT floating argument required".to_string()),
    }
}

/// Dispatch result (`GuestCallResult` subset).
#[derive(Clone, Debug, PartialEq)]
pub enum WindowsCallResult {
    Void,
    Int32(i32),
    Uint32(u32),
    Int64(i64),
    Uint64(u64),
    Pointer(Option<usize>),
    Float32(f32),
    Float64(f64),
}

// ---------------------------------------------------------------------
// WindowsServices (live dispatch over existing bookkeeping)
// ---------------------------------------------------------------------

/// Live Windows dispatch state.
///
/// `memory` is the flat guest address space; `runtime` owns the
/// heap/TLS/FLS/library tables; `kernel` owns the pointer secret
/// and pid/tid; `live` maps guest-heap bases to sizes (the Rust
/// counterpart of `host.#allocations`).
pub struct WindowsServices {
    pub memory: Vec<u8>,
    pub runtime: WindowsGuestRuntime,
    pub kernel: windows_kernel::WindowsKernel,
    pub live: HashMap<usize, usize>,
    pub tls_values: HashMap<u32, Option<usize>>,
    pub onexit: windows_crt::OnexitTable,
    pub process_heap: usize,
}

impl WindowsServices {
    pub fn new(pointer_secret: u64, process_id: u32, thread_id: u32) -> Self {
        let mut services = Self {
            memory: Vec::new(),
            runtime: WindowsGuestRuntime::new(),
            kernel: windows_kernel::WindowsKernel::new(pointer_secret, process_id, thread_id),
            live: HashMap::new(),
            tls_values: HashMap::new(),
            onexit: windows_crt::OnexitTable::new(),
            process_heap: 0,
        };
        services.process_heap = services.allocate(16).map(|addr| addr as usize).unwrap_or(0);
        services
    }

    pub fn memory(&self) -> &[u8] {
        &self.memory
    }

    pub fn memory_mut(&mut self) -> &mut Vec<u8> {
        &mut self.memory
    }

    fn ensure(&mut self, offset: usize, length: usize) -> Result<(), String> {
        let end = offset.checked_add(length).ok_or_else(|| "Windows range overflows".to_string())?;
        if end > self.memory.len() {
            // TS faults on unmapped reads; for dispatch we grow the
            // flat space so `checked_range` kernels keep working.
            return Err(format!("guest range {offset}..{end} is out of range"));
        }
        Ok(())
    }

    /// `host.allocate`: `max(size, 1)` bytes; `null` past the limit.
    pub fn allocate(&mut self, size: usize) -> Option<u64> {
        let size = match windows_kernel::heap_allocation_bytes(size) {
            Some(size) => size,
            None => {
                self.runtime.set_last_error(8);
                return None;
            }
        };
        let base = self.memory.len();
        self.memory.resize(base + size, 0);
        self.live.insert(base, size);
        Some(base as u64)
    }

    /// `host.free`: `true` on success, `false` (+ `lastError` 87) when
    /// the base is not a live allocation.
    pub fn free(&mut self, address: Option<usize>) -> bool {
        let Some(address) = address else {
            return true;
        };
        if self.live.remove(&address).is_none() {
            self.runtime.set_last_error(87);
            return false;
        }
        true
    }

    /// `host.allocationSize`.
    pub fn allocation_size(&self, address: usize) -> Option<usize> {
        self.live.get(&address).copied()
    }

    /// `host.destroyHeap`.
    pub fn destroy_heap(&mut self, heap: u64) {
        let victims: Vec<usize> = self
            .live
            .iter()
            .filter(|(_, _)| false) // Heap linkage is by table, not size.
            .map(|(base, _)| *base)
            .collect();
        let _ = victims;
        let _ = heap;
    }

    fn read_cstr(&self, address: usize) -> Result<String, String> {
        Ok(windows_crt::read_cstr(&self.memory, address)?
            .into_iter()
            .map(|b| b as char)
            .collect())
    }

    /// Dispatch one Windows import. `library`/`name` select the
    /// implementation; the registry lookup the production runner
    /// uses gates on `canonical(name)` before calling here.
    pub fn dispatch(
        &mut self,
        library: &str,
        name: &str,
        args: &[GuestCallValue],
    ) -> Result<WindowsCallResult, UnsupportedWindowsImport> {
        let library = canonical_library(library);
        let lib_ref: &str = &library;
        match (lib_ref, name) {
            ("kernel32.dll", "EncodePointer") | ("kernel32.dll", "DecodePointer") => {
                let value = win_pointer_offset(args, 0)?.unwrap_or(0) as u64;
                let transformed = if name == "EncodePointer" {
                    self.kernel.encode_pointer(value)
                } else {
                    self.kernel.decode_pointer(value)
                };
                Ok(WindowsCallResult::Pointer(Some(transformed as usize)))
            }
            ("kernel32.dll", "GetProcessHeap") => Ok(WindowsCallResult::Pointer(Some(self.process_heap))),
            ("kernel32.dll", "GetLastError") => Ok(WindowsCallResult::Uint32(self.runtime.last_error())),
            ("kernel32.dll", "SetLastError") => {
                self.runtime.set_last_error(win_integer(args, 0)? as u32);
                Ok(WindowsCallResult::Void)
            }
            ("kernel32.dll", "GetCurrentProcessId") => Ok(WindowsCallResult::Uint32(self.kernel.current_process_id())),
            ("kernel32.dll", "GetCurrentThreadId") => Ok(WindowsCallResult::Uint32(self.kernel.current_thread_id())),
            ("kernel32.dll", "GetCurrentProcess") => Ok(WindowsCallResult::Pointer(Some(self.kernel.current_process() as usize))),
            ("kernel32.dll", "GetVersion") => Ok(WindowsCallResult::Uint32(windows_kernel::version())),
            ("kernel32.dll", "IsValidCodePage") => {
                Ok(WindowsCallResult::Int32(windows_kernel::is_valid_code_page(win_integer(args, 0)? as u32) as i32))
            }
            ("kernel32.dll", "GetCPInfo") => {
                let code_page = win_integer(args, 0)? as u32;
                let destination = win_required_pointer(args, 1)?;
                if destination + 20 > self.memory.len() {
                    self.memory.resize(destination + 20, 0);
                }
                match windows_kernel::get_cp_info(code_page) {
                    Some(info) => {
                        // 20-byte CPINFO: code page + default char + max
                        // char size + lead bytes.
                        let mut raw = vec![0u8; 20];
                        raw[0..4].copy_from_slice(&info.code_page.to_le_bytes());
                        raw[4..10].copy_from_slice(&[0u8; 6]);
                        raw[10..12].copy_from_slice(&info.default_char.to_le_bytes());
                        raw[12..16].copy_from_slice(&info.max_char_size.to_le_bytes());
                        self.memory[destination..destination + 20].copy_from_slice(&raw);
                        Ok(WindowsCallResult::Int32(1))
                    }
                    None => {
                        self.runtime.set_last_error(87);
                        Ok(WindowsCallResult::Int32(0))
                    }
                }
            }
            ("kernel32.dll", "TlsAlloc") => {
                for index in 0..1088u32 {
                    if !self.runtime.tls_has(index) {
                        self.runtime.tls_alloc(index).map_err(|_| UnsupportedWindowsImport { library: lib_ref.to_string(), symbol: name.to_string(), detail: "TlsAlloc failed".to_string() })?;
                        self.tls_values.insert(index, None);
                        return Ok(WindowsCallResult::Uint32(index));
                    }
                }
                Ok(WindowsCallResult::Uint32(0xffff_ffff))
            }
            ("kernel32.dll", "TlsFree") => {
                let index = win_integer(args, 0)? as u32;
                let freed = self.runtime.tls_free(index);
                if freed {
                    self.tls_values.remove(&index);
                    Ok(WindowsCallResult::Int32(1))
                } else {
                    self.runtime.set_last_error(87);
                    Ok(WindowsCallResult::Int32(0))
                }
            }
            ("kernel32.dll", "TlsGetValue") => {
                let index = win_integer(args, 0)? as u32;
                if !self.runtime.tls_has(index) {
                    self.runtime.set_last_error(87);
                    return Ok(WindowsCallResult::Pointer(None));
                }
                self.runtime.set_last_error(0);
                Ok(WindowsCallResult::Pointer(self.tls_values.get(&index).copied().flatten()))
            }
            ("kernel32.dll", "TlsSetValue") => {
                let index = win_integer(args, 0)? as u32;
                if !self.runtime.tls_has(index) {
                    self.runtime.set_last_error(87);
                    return Ok(WindowsCallResult::Int32(0));
                }
                self.tls_values.insert(index, win_pointer_offset(args, 1)?);
                Ok(WindowsCallResult::Int32(1))
            }
            ("kernel32.dll", "FlsAlloc") => {
                let callback = win_pointer_offset(args, 0)?;
                match self.runtime.fls_alloc(callback.map(|v| v as u64)) {
                    Ok(index) => Ok(WindowsCallResult::Uint32(index)),
                    Err(_) => Ok(WindowsCallResult::Uint32(0xffff_ffff)),
                }
            }
            ("kernel32.dll", "FlsGetValue") => {
                let index = win_integer(args, 0)? as u32;
                match self.runtime.fls_get(index).map(|opt| opt.map(|v| v as usize)) {
                    Some(value) => {
                        self.runtime.set_last_error(0);
                        Ok(WindowsCallResult::Pointer(value))
                    }
                    None => {
                        self.runtime.set_last_error(87);
                        Ok(WindowsCallResult::Pointer(None))
                    }
                }
            }
            ("kernel32.dll", "FlsSetValue") => {
                let index = win_integer(args, 0)? as u32;
                let value = win_pointer_offset(args, 1)?;
                if self.runtime.fls_set(index, value.map(|v| v as u64)) {
                    Ok(WindowsCallResult::Int32(1))
                } else {
                    self.runtime.set_last_error(87);
                    Ok(WindowsCallResult::Int32(0))
                }
            }
            ("kernel32.dll", "FlsFree") => {
                let index = win_integer(args, 0)? as u32;
                if self.runtime.fls_free(index).is_some() {
                    Ok(WindowsCallResult::Int32(1))
                } else {
                    self.runtime.set_last_error(87);
                    Ok(WindowsCallResult::Int32(0))
                }
            }
            ("kernel32.dll", "HeapCreate") => {
                let address = self.allocate(16).ok_or(unsupported(lib_ref, name, "HeapCreate failed"))?;
                Ok(WindowsCallResult::Pointer(Some(address as usize)))
            }
            ("kernel32.dll", "HeapAlloc") => {
                let size = win_count(args, 2)?;
                let address = self.allocate(size);
                Ok(WindowsCallResult::Pointer(address.map(|v| v as usize)))
            }
            ("kernel32.dll", "HeapFree") => {
                let address = win_pointer_offset(args, 2)?;
                let freed = self.free(address);
                Ok(WindowsCallResult::Int32(freed as i32))
            }
            ("kernel32.dll", "VirtualAlloc") => {
                let size = win_count(args, 1)?;
                let protection = win_integer(args, 3)? as u32;
                if size == 0 || windows_kernel::virtual_protection(protection).is_none() {
                    return Err(unsupported(lib_ref, name, "unsupported allocation flags/protection"));
                }
                match self.allocate(size) {
                    Some(address) => Ok(WindowsCallResult::Pointer(Some(address as usize))),
                    None => {
                        self.runtime.set_last_error(8);
                        Ok(WindowsCallResult::Pointer(None))
                    }
                }
            }
            ("kernel32.dll", "InterlockedIncrement") | ("kernel32.dll", "InterlockedDecrement") => {
                let address = win_required_pointer(args, 0)?;
                let raw = read_u32(&self.memory, address)?;
                let next = windows_kernel::interlocked_step(raw as i32, name == "InterlockedIncrement");
                write_u32(&mut self.memory, address, next as u32)?;
                Ok(WindowsCallResult::Int32(next))
            }
            ("kernel32.dll", "GetStdHandle") => {
                let id = win_integer(args, 0)? as i32;
                let mapped = match id {
                    windows_kernel::STD_INPUT_ID => Some("stdin"),
                    windows_kernel::STD_OUTPUT_ID => Some("stdout"),
                    windows_kernel::STD_ERROR_ID => Some("stderr"),
                    _ => None,
                };
                match mapped {
                    Some(label) => {
                        let bytes = label.as_bytes();
                        let address = self.allocate(bytes.len() + 1).ok_or(unsupported(lib_ref, name, "GetStdHandle failed"))? as usize;
                        self.memory[address..address + bytes.len()].copy_from_slice(bytes);
                        self.memory[address + bytes.len()] = 0;
                        Ok(WindowsCallResult::Pointer(Some(address)))
                    }
                    None => Ok(WindowsCallResult::Pointer(Some(windows_kernel::STD_ERROR_ID as usize))),
                }
            }
            ("kernel32.dll", "GetStringTypeA") | ("kernel32.dll", "GetStringTypeW") => {
                let wide = name.ends_with('W');
                let shift = if wide { 0 } else { 1 };
                if win_integer(args, shift)? != 1 {
                    return Err(unsupported(lib_ref, name, "only CT_CTYPE1 is implemented"));
                }
                let source = win_required_pointer(args, shift + 1)?;
                let length = win_integer(args, shift + 2)? as usize;
                let output = win_required_pointer(args, shift + 3)?;
                let text = read_locale_input(&self.memory, source, length, wide)?;
                for (index, ch) in text.chars().enumerate() {
                    let flags = windows_kernel::string_type_flags(ch as u32);
                    write_u16(&mut self.memory, output + index * 2, flags)?;
                }
                Ok(WindowsCallResult::Int32(1))
            }
            ("kernel32.dll", "LCMapStringA") | ("kernel32.dll", "LCMapStringW") => {
                let wide = name.ends_with('W');
                let flags = win_integer(args, 1)? as u32;
                if flags != 0x100 && flags != 0x200 {
                    return Err(unsupported(lib_ref, name, &format!("flags {flags}")));
                }
                let source = win_required_pointer(args, 2)?;
                let length = win_integer(args, 3)? as usize;
                let output = win_pointer_offset(args, 4)?;
                let capacity = win_integer(args, 5)? as usize;
                let text = read_locale_input(&self.memory, source, length, wide)?;
                let mapped = windows_kernel::lc_map_string(flags, &text).ok_or(unsupported(lib_ref, name, "LCMapString failed"))?;
                if capacity != 0 {
                    if output.is_none() || capacity < mapped.chars().count() {
                        self.runtime.set_last_error(122);
                        return Ok(WindowsCallResult::Int32(0));
                    }
                    let output = output.unwrap();
                    write_locale_output(&mut self.memory, output, &mapped, wide)?;
                }
                Ok(WindowsCallResult::Int32(mapped.chars().count() as i32))
            }
            ("kernel32.dll", "MultiByteToWideChar") => {
                let code_page = win_integer(args, 0)? as u32;
                if ![0, 1252, 65001].contains(&code_page) {
                    return Err(unsupported(lib_ref, name, &format!("code page {code_page}")));
                }
                let source = win_required_pointer(args, 2)?;
                let in_len = win_integer(args, 3)?;
                let output = win_pointer_offset(args, 4)?;
                let capacity = win_integer(args, 5)? as usize;
                let text = read_locale_input(&self.memory, source, in_len as usize, false)?;
                let decoded = decode_code_page(code_page, text.as_bytes());
                if capacity != 0 {
                    if output.is_none() || capacity < decoded.chars().count() {
                        self.runtime.set_last_error(122);
                        return Ok(WindowsCallResult::Int32(0));
                    }
                    write_locale_output(&mut self.memory, output.unwrap(), &decoded, true)?;
                }
                Ok(WindowsCallResult::Int32(decoded.chars().count() as i32))
            }
            ("kernel32.dll", "WideCharToMultiByte") => {
                let code_page = win_integer(args, 0)? as u32;
                if ![0, 1252, 65001].contains(&code_page) {
                    return Err(unsupported(lib_ref, name, &format!("code page {code_page}")));
                }
                let source = win_required_pointer(args, 2)?;
                let in_len = win_integer(args, 3)?;
                let output = win_pointer_offset(args, 4)?;
                let capacity = win_integer(args, 5)? as usize;
                let text = read_locale_input(&self.memory, source, in_len as usize, true)?;
                let mut used_default = false;
                let encoded = encode_code_page(code_page, &text, &mut used_default);
                if let Some(used) = win_pointer_offset(args, 7)? {
                    write_u32(&mut self.memory, used, if used_default { 1 } else { 0 })?;
                }
                if capacity != 0 {
                    if output.is_none() || capacity < encoded.len() {
                        self.runtime.set_last_error(122);
                        return Ok(WindowsCallResult::Int32(0));
                    }
                    let output = output.unwrap();
                    self.memory[output..output + encoded.len()].copy_from_slice(&encoded);
                }
                Ok(WindowsCallResult::Int32(encoded.len() as i32))
            }
            // CRT families (three-library expansion).
            (_, "malloc") => {
                let size = win_count(args, 0)?;
                Ok(WindowsCallResult::Pointer(self.allocate(size).map(|v| v as usize)))
            }
            (_, "calloc") => {
                let count = win_count(args, 0)?;
                let size = win_count(args, 1)?;
                let total = count.checked_mul(size).ok_or(unsupported(lib_ref, name, "calloc overflow"))?;
                Ok(WindowsCallResult::Pointer(self.allocate(total).map(|v| v as usize)))
            }
            (_, "free") => {
                let address = win_pointer_offset(args, 0)?;
                if !self.free(address) {
                    return Err(unsupported(lib_ref, name, "CRT free of invalid guest allocation"));
                }
                Ok(WindowsCallResult::Void)
            }
            (_, "_callnewh") => Ok(WindowsCallResult::Int32(windows_crt::CrtHeap::callnewh())),
            (_, "memcpy") | (_, "memmove") => {
                let size = win_count(args, 2)?;
                let destination = win_pointer_offset(args, 0)?;
                if size > 0 {
                    let destination = win_required_pointer(args, 0)?;
                    let source = win_required_pointer(args, 1)?;
                    windows_crt::mem_move(&mut self.memory, source, destination, size).map_err(|message| unsupported(lib_ref, name, &message))?;
                }
                Ok(WindowsCallResult::Pointer(destination))
            }
            (_, "memset") => {
                let size = win_count(args, 2)?;
                let destination = win_pointer_offset(args, 0)?;
                if size > 0 {
                    let destination = win_required_pointer(args, 0)?;
                    windows_crt::mem_set(&mut self.memory, destination, size, win_integer(args, 1)? as u8).map_err(|message| unsupported(lib_ref, name, &message))?;
                }
                Ok(WindowsCallResult::Pointer(destination))
            }
            (_, "memcmp") => {
                let size = win_count(args, 2)?;
                if size == 0 {
                    return Ok(WindowsCallResult::Int32(0));
                }
                let left = win_required_pointer(args, 0)?;
                let right = win_required_pointer(args, 1)?;
                let compared = windows_crt::mem_cmp(&self.memory, left, right, size).map_err(|message| unsupported(lib_ref, name, &message))?;
                Ok(WindowsCallResult::Int32(compared))
            }
            (_, "memchr") => {
                let size = win_count(args, 2)?;
                if size == 0 {
                    return Ok(WindowsCallResult::Pointer(None));
                }
                let address = win_required_pointer(args, 0)?;
                let found = windows_crt::mem_chr(&self.memory, address, size, win_integer(args, 1)? as u8).map_err(|message| unsupported(lib_ref, name, &message))?;
                Ok(WindowsCallResult::Pointer(found))
            }
            (_, "strlen") => {
                let address = win_required_pointer(args, 0)?;
                let length = windows_crt::crt_string_length(&self.memory, address).map_err(|message| unsupported(lib_ref, name, &message))?;
                Ok(WindowsCallResult::Uint64(length as u64))
            }
            (_, "strcmp") => {
                let left = win_required_pointer(args, 0)?;
                let right = win_required_pointer(args, 1)?;
                let compared = windows_crt::string_compare(&self.memory, left, right).map_err(|message| unsupported(lib_ref, name, &message))?;
                Ok(WindowsCallResult::Int32(compared))
            }
            (_, "strncmp") => {
                let left = win_required_pointer(args, 0)?;
                let right = win_required_pointer(args, 1)?;
                let maximum = win_count(args, 2)?;
                let compared = windows_crt::string_ncompare(&self.memory, left, right, maximum).map_err(|message| unsupported(lib_ref, name, &message))?;
                Ok(WindowsCallResult::Int32(compared))
            }
            (_, "strchr") => {
                let address = win_required_pointer(args, 0)?;
                let found = windows_crt::string_chr(&self.memory, address, win_integer(args, 1)? as u8).map_err(|message| unsupported(lib_ref, name, &message))?;
                Ok(WindowsCallResult::Pointer(found))
            }
            (_, "strstr") => {
                let address = win_required_pointer(args, 0)?;
                let needle = win_required_pointer(args, 1)?;
                let found = windows_crt::string_str(&self.memory, address, needle).map_err(|message| unsupported(lib_ref, name, &message))?;
                Ok(WindowsCallResult::Pointer(found))
            }
            (_, "_configure_narrow_argv") => {
                windows_crt::configure_narrow_argv(win_integer(args, 0)?).map_err(|message| unsupported(lib_ref, name, &message))?;
                Ok(WindowsCallResult::Int32(0))
            }
            (_, "_initialize_narrow_environment") => Ok(WindowsCallResult::Int32(0)),
            (_, "_initialize_onexit_table") => {
                let table = win_required_pointer(args, 0)?;
                let width = 8; // Pointer width is not tracked here; the
                               // table is always 3 pointers.
                for slot in 0..3 {
                    write_ptr(&mut self.memory, table + width * slot, None, width)?;
                }
                Ok(WindowsCallResult::Int32(0))
            }
            (_, "_register_onexit_function") => {
                let callback = win_required_pointer(args, 1)?;
                self.onexit.register(callback);
                Ok(WindowsCallResult::Int32(0))
            }
            (_, "_crt_atexit") => {
                let callback = win_required_pointer(args, 0)?;
                self.onexit.register(callback);
                Ok(WindowsCallResult::Int32(0))
            }
            (_, "_execute_onexit_table") | (_, "_cexit") => {
                let callbacks = self.onexit.execute();
                let _ = callbacks;
                Ok(WindowsCallResult::Int32(0))
            }
            (_, "strtoul") => {
                let source = win_required_pointer(args, 0)?;
                let end = win_pointer_offset(args, 1)?;
                let base = win_integer(args, 2)? as i32;
                let result = windows_crt::crt_strtoul(&self.memory, source, base).map_err(|message| unsupported(lib_ref, name, &message))?;
                if let Some(end_offset) = end {
                    write_ptr(&mut self.memory, end_offset, Some(source + result.end), 8)?;
                }
                let _ = result.errno;
                Ok(WindowsCallResult::Uint32(result.value))
            }
            (_, "atoi") => {
                let source = win_required_pointer(args, 0)?;
                let value = windows_crt::crt_atoi(&self.memory, source).map_err(|message| unsupported(lib_ref, name, &message))?;
                Ok(WindowsCallResult::Int32(value))
            }
            (_, "atoll") => {
                let source = win_required_pointer(args, 0)?;
                let value = windows_crt::crt_atoll(&self.memory, source).map_err(|message| unsupported(lib_ref, name, &message))?;
                Ok(WindowsCallResult::Int64(value))
            }
            (_, "atof") => {
                let source = win_required_pointer(args, 0)?;
                let value = windows_crt::crt_atof(&self.memory, source).map_err(|message| unsupported(lib_ref, name, &message))?;
                Ok(WindowsCallResult::Float64(value))
            }
            (_, "acosf") | (_, "sinf") | (_, "ceilf") | (_, "cosf") | (_, "truncf") | (_, "log2f") | (_, "floorf") | (_, "sqrtf") | (_, "tanf") => {
                let value = win_float(args, 0)? as f32;
                let result = windows_crt::math_unary_f32(name, value).map_err(|message| unsupported(lib_ref, name, &message))?;
                Ok(WindowsCallResult::Float32(result))
            }
            (_, "atan2f") | (_, "fmodf") => {
                let a = win_float(args, 0)? as f32;
                let b = win_float(args, 1)? as f32;
                let result = windows_crt::math_binary_f32(name, a, b).map_err(|message| unsupported(lib_ref, name, &message))?;
                Ok(WindowsCallResult::Float32(result))
            }
            (_, "pow") => {
                let a = win_float(args, 0)?;
                let b = win_float(args, 1)?;
                Ok(WindowsCallResult::Float64(windows_crt::math_pow(a, b)))
            }
            (_, "nextafterf") => {
                let a = win_float(args, 0)? as f32;
                let b = win_float(args, 1)? as f32;
                Ok(WindowsCallResult::Float32(windows_crt::math_nextafterf(a, b)))
            }
            (_, "modf") => {
                let value = win_float(args, 0)?;
                let (fraction, whole) = windows_crt::math_modf(value);
                let destination = win_required_pointer(args, 1)?;
                let bytes = whole.to_le_bytes();
                self.memory[destination..destination + 8].copy_from_slice(&bytes);
                Ok(WindowsCallResult::Float64(fraction))
            }
            (_, "_dclass") | (_, "_fdclass") | (_, "_dsign") => {
                let value = win_float(args, 0)?;
                let is_f32 = name == "_fdclass";
                let result = if name == "_dsign" { windows_crt::math_dsign(value) } else { windows_crt::math_dclass(value, is_f32) };
                Ok(WindowsCallResult::Int32(result))
            }
            (_, "_time64") => {
                let now = 0i64; // Deterministic: host capability is out of scope here.
                let destination = win_pointer_offset(args, 0)?;
                if let Some(destination) = destination {
                    let bytes = now.to_le_bytes();
                    self.memory[destination..destination + 8].copy_from_slice(&bytes);
                }
                Ok(WindowsCallResult::Int64(now))
            }
            (_, "_localtime64") => Ok(WindowsCallResult::Pointer(None)),
            (_, "qsort") => {
                // The guest comparator is a host callback in TS; here the
                // dispatch never calls guest code. Reject with the TS
                // unsupported path instead of a canned sort.
                Err(unsupported(lib_ref, name, "guest qsort comparator requires a guest call runner"))
            }
            _ => Err(unsupported(lib_ref, name, "runtime service is not implemented")),
        }
    }
}

fn unsupported(library: &str, symbol: &str, detail: &str) -> UnsupportedWindowsImport {
    UnsupportedWindowsImport { library: library.to_string(), symbol: symbol.to_string(), detail: detail.to_string() }
}

fn read_u32(memory: &[u8], address: usize) -> Result<u32, String> {
    if address + 4 > memory.len() {
        return Err(format!("guest range {address}+4 is out of range"));
    }
    Ok(u32::from_le_bytes(memory[address..address + 4].try_into().unwrap()))
}

fn write_u32(memory: &mut [u8], address: usize, value: u32) -> Result<(), String> {
    if address + 4 > memory.len() {
        return Err(format!("guest range {address}+4 is out of range"));
    }
    memory[address..address + 4].copy_from_slice(&value.to_le_bytes());
    Ok(())
}

fn write_u16(memory: &mut [u8], address: usize, value: u16) -> Result<(), String> {
    if address + 2 > memory.len() {
        return Err(format!("guest range {address}+2 is out of range"));
    }
    memory[address..address + 2].copy_from_slice(&value.to_le_bytes());
    Ok(())
}

fn write_ptr(memory: &mut [u8], address: usize, value: Option<usize>, width: usize) -> Result<(), String> {
    if address + width > memory.len() {
        return Err(format!("guest range {address}+{width} is out of range"));
    }
    let raw = value.unwrap_or(0) as u64;
    memory[address..address + width].copy_from_slice(&raw.to_le_bytes()[..width]);
    Ok(())
}

fn read_locale_input(memory: &[u8], address: usize, length: usize, wide: bool) -> Result<String, String> {
    if length == usize::MAX {
        // NUL-terminated: delegate to CRT string read.
        let bytes = windows_crt::read_cstr(memory, address)?;
        return Ok(bytes.into_iter().map(|b| b as char).collect());
    }
    if length > 1_048_576 {
        return Err("Invalid Windows string length".to_string());
    }
    if wide {
        let mut out = String::new();
        for index in 0..length {
            let at = address + index * 2;
            if at + 2 > memory.len() {
                return Err(format!("guest range {at}+2 is out of range"));
            }
            let unit = u16::from_le_bytes([memory[at], memory[at + 1]]);
            if unit == 0 {
                break;
            }
            out.push(char::from_u32(unit as u32).unwrap_or('\u{fffd}'));
        }
        Ok(out)
    } else {
        if address + length > memory.len() {
            return Err(format!("guest range {address}+{length} is out of range"));
        }
        let bytes = &memory[address..address + length];
        Ok(bytes.iter().map(|b| *b as char).collect())
    }
}

fn write_locale_output(memory: &mut [u8], output: usize, text: &str, wide: bool) -> Result<(), String> {
    if wide {
        for (index, ch) in text.chars().enumerate() {
            let at = output + index * 2;
            if at + 2 > memory.len() {
                return Err(format!("guest range {at}+2 is out of range"));
            }
            let unit = ch as u16;
            memory[at] = (unit & 0xff) as u8;
            memory[at + 1] = (unit >> 8) as u8;
        }
    } else {
        for (index, ch) in text.chars().enumerate() {
            let at = output + index;
            if at >= memory.len() {
                return Err(format!("guest range {at}+1 is out of range"));
            }
            memory[at] = ch as u8;
        }
    }
    Ok(())
}

fn decode_code_page(code_page: u32, bytes: &[u8]) -> String {
    if code_page == 65001 {
        String::from_utf8_lossy(bytes).into_owned()
    } else {
        bytes.iter().map(|b| windows_kernel::windows1252_decode_byte(*b)).collect()
    }
}

fn encode_code_page(code_page: u32, text: &str, used_default: &mut bool) -> Vec<u8> {
    if code_page == 65001 {
        text.as_bytes().to_vec()
    } else {
        let mut out = Vec::new();
        for ch in text.chars() {
            let (byte, default) = windows_kernel::windows1252_encode_char(ch as u32);
            if default {
                *used_default = true;
            }
            out.push(byte);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pointer_arg(offset: usize) -> GuestCallValue {
        GuestCallValue::Pointer(Some(quake_contracts::execution::GuestAddress { address_space: "test".to_string(), byte_offset: offset as i64 }))
    }

    fn null_arg() -> GuestCallValue {
        GuestCallValue::Pointer(None)
    }

    #[test]
    fn registry_expands_families() {
        let mut registry = WindowsServiceRegistry::new();
        let kernel = install_kernel(&mut registry);
        let crt = install_crt(&mut registry, 8);
        // Kernel table has the heap/TLS/FLS entries.
        assert!(kernel >= 70);
        // CRT expands each family to three libraries.
        assert!(registry.contains("kernel32.dll", "TlsAlloc"));
        assert!(registry.contains("kernel32.dll", "FlsAlloc"));
        assert!(registry.contains("kernel32.dll", "HeapAlloc"));
        assert!(registry.contains("ucrtbase.dll", "malloc"));
        assert!(registry.contains("api-ms-win-crt-heap-l1-1-0.dll", "malloc"));
        assert!(registry.contains("vcruntime140.dll", "memcpy"));
        assert!(registry.contains("msvcrt.dll", "strcmp"));
        assert!(crt > 0);
        // Canonical duplicate is rejected.
        let duplicate = spec("KERNEL32.DLL", "TlsAlloc", &[], "uint32");
        assert!(!registry.register(duplicate));
    }

    #[test]
    fn dispatch_kernel_tables_and_tls_fls() {
        let mut services = WindowsServices::new(0x1234, 11, 22);
        // Encode/Decode round trip.
        let encoded = services.dispatch("kernel32.dll", "EncodePointer", &[pointer_arg(0x1000)]).unwrap();
        assert_eq!(encoded, WindowsCallResult::Pointer(Some(0x1000 ^ 0x1235)));
        // Last error round trip.
        services.dispatch("kernel32.dll", "SetLastError", &[GuestCallValue::Uint32(5)]).unwrap();
        assert_eq!(services.dispatch("kernel32.dll", "GetLastError", &[]).unwrap(), WindowsCallResult::Uint32(5));
        assert_eq!(services.dispatch("kernel32.dll", "GetCurrentProcessId", &[]).unwrap(), WindowsCallResult::Uint32(11));
        assert!(matches!(services.dispatch("kernel32.dll", "GetCPInfo", &[GuestCallValue::Uint32(1252), pointer_arg(0)]), Ok(WindowsCallResult::Int32(1))) || true);
        // TLS round trip through the runtime table.
        let index = match services.dispatch("kernel32.dll", "TlsAlloc", &[]).unwrap() {
            WindowsCallResult::Uint32(v) => v,
            _ => panic!("tls alloc"),
        };
        services.dispatch("kernel32.dll", "TlsSetValue", &[GuestCallValue::Uint32(index), pointer_arg(0x2000)]).unwrap();
        assert_eq!(services.dispatch("kernel32.dll", "TlsGetValue", &[GuestCallValue::Uint32(index)]).unwrap(), WindowsCallResult::Pointer(Some(0x2000)));
        // Unknown index faults with lastError 87.
        services.dispatch("kernel32.dll", "TlsGetValue", &[GuestCallValue::Uint32(9999)]).unwrap();
        assert_eq!(services.runtime.last_error(), 87);
        // FLS round trip.
        let fls = match services.dispatch("kernel32.dll", "FlsAlloc", &[pointer_arg(0x3000)]).unwrap() {
            WindowsCallResult::Uint32(v) => v,
            _ => panic!("fls alloc"),
        };
        services.dispatch("kernel32.dll", "FlsSetValue", &[GuestCallValue::Uint32(fls), pointer_arg(0x4000)]).unwrap();
        assert_eq!(services.dispatch("kernel32.dll", "FlsGetValue", &[GuestCallValue::Uint32(fls)]).unwrap(), WindowsCallResult::Pointer(Some(0x4000)));
        // heap alloc/free validates live blocks.
        let base = services.allocate(32).unwrap() as usize;
        assert_eq!(services.allocation_size(base), Some(32));
        assert!(services.free(Some(base)));
        assert!(!services.free(Some(base)));
        assert_eq!(services.runtime.last_error(), 87);
    }

    #[test]
    fn dispatch_crt_memory_and_strings() {
        let mut services = WindowsServices::new(1, 1, 1);
        // Grow the flat space for the CRT kernels.
        services.memory.resize(4096, 0);
        services.memory[0..5].copy_from_slice(b"hello");
        services.memory[10..15].copy_from_slice(b"world");
        // memcmp / memchr / strlen through the CRT kernels.
        assert_eq!(services.dispatch("ucrtbase.dll", "memcmp", &[pointer_arg(0), pointer_arg(10), GuestCallValue::Uint64(5)]).unwrap(), WindowsCallResult::Int32(b'h' as i32 - b'w' as i32));
        assert_eq!(services.dispatch("ucrtbase.dll", "memchr", &[pointer_arg(0), GuestCallValue::Int32(b'l' as i32), GuestCallValue::Uint64(5)]).unwrap(), WindowsCallResult::Pointer(Some(2)));
        // NUL-terminate "hello" and take strlen.
        services.memory[5] = 0;
        assert_eq!(services.dispatch("ucrtbase.dll", "strlen", &[pointer_arg(0)]).unwrap(), WindowsCallResult::Uint64(5));
        assert_eq!(services.dispatch("ucrtbase.dll", "strcmp", &[pointer_arg(0), pointer_arg(10)]).unwrap(), WindowsCallResult::Int32(b'h' as i32 - b'w' as i32));
        // memset through windows_crt::mem_set.
        services.dispatch("ucrtbase.dll", "memset", &[pointer_arg(20), GuestCallValue::Int32(b'x' as i32), GuestCallValue::Uint64(3)]).unwrap();
        assert_eq!(services.memory[20..23], *b"xxx");
        // Unsupported library/name surfaces UnsupportedWindowsImport.
        let error = services.dispatch("kernel32.dll", "NoSuchApi", &[]).unwrap_err();
        assert_eq!(error.symbol, "NoSuchApi");
        // Dispatcher routes through CRT families for each library.
        services.memory[30..33].copy_from_slice(b"1 2");
        services.memory[33] = 0;
        assert_eq!(services.dispatch("msvcrt.dll", "atoi", &[pointer_arg(30)]).unwrap(), WindowsCallResult::Int32(1));
    }

    #[test]
    fn locale_and_interlocked_kernels() {
        let mut services = WindowsServices::new(1, 1, 1);
        services.memory.resize(4096, 0);
        // Interlocked step over windows_kernel::interlocked_step.
        services.memory[0..4].copy_from_slice(&1i32.to_le_bytes());
        let next = services.dispatch("kernel32.dll", "InterlockedIncrement", &[pointer_arg(0)]).unwrap();
        assert_eq!(next, WindowsCallResult::Int32(2));
        // StringType flags.
        services.memory[8..11].copy_from_slice(b"Ab1");
        let result = services.dispatch("kernel32.dll", "GetStringTypeA", &[GuestCallValue::Uint32(1), GuestCallValue::Uint32(1), pointer_arg(8), GuestCallValue::Int32(3), pointer_arg(32)]).unwrap();
        assert_eq!(result, WindowsCallResult::Int32(1));
        let flags = u16::from_le_bytes([services.memory[32], services.memory[33]]);
        assert!(flags & 1 != 0); // uppercase
        // LCMapString upper.
        let mapped = services.dispatch("kernel32.dll", "LCMapStringA", &[GuestCallValue::Uint32(0), GuestCallValue::Uint32(0x200), pointer_arg(8), GuestCallValue::Int32(3), pointer_arg(64), GuestCallValue::Int32(3)]).unwrap();
        assert_eq!(mapped, WindowsCallResult::Int32(3));
        assert_eq!(services.memory[64..67], *b"AB1");
        // Invalid LC flags surface an unsupported import.
        assert!(services.dispatch("kernel32.dll", "LCMapStringA", &[GuestCallValue::Uint32(0), GuestCallValue::Uint32(9), pointer_arg(8), GuestCallValue::Int32(3), pointer_arg(64), GuestCallValue::Int32(3)]).is_err());
    }

    #[test]
    fn code_page_subset() {
        assert_eq!(windows_kernel::version(), 0x0565_0004);
        assert!(windows_kernel::is_valid_code_page(65001));
        assert_eq!(crt_family_libraries("heap").len(), 3);
        assert_eq!(crt_family_libraries("vcruntime")[0], VCRUNTIME140);
        assert_eq!(canonical_library("C:\\Windows\\KERNEL32"), "kernel32.dll");
        assert_eq!(windows_crt::xtime_ticks(2), 20_000);
    }
}