// SPDX-License-Identifier: GPL-2.0-or-later
//! Native Linux/Unix `.so` dynamic loader for Quake II game modules.
//!
//! Before calling `dlopen`, [`NativeQ2Library::open`] inspects the file's
//! header to cleanly reject Windows PE/DLL binaries, non-ELF files, wrong-endian
//! files, non-shared objects, and mismatched CPU architectures (such as i386
//! `.so` modules on an x86_64 host) with a clear fallback error instead of
//! failing inside the dynamic linker.

use std::cell::RefCell;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::{Path, PathBuf};

/// ELF header constants used for native ABI pre-validation.
const ELF_MAGIC: [u8; 4] = [0x7f, b'E', b'L', b'F'];
const ELFCLASS32: u8 = 1;
const ELFCLASS64: u8 = 2;
const ELFDATA2LSB: u8 = 1;
const ELFDATA2MSB: u8 = 2;
const ET_DYN: u16 = 3;

const EM_386: u16 = 3;
const EM_ARM: u16 = 40;
const EM_X86_64: u16 = 62;
const EM_AARCH64: u16 = 183;
const EM_RISCV: u16 = 243;

/// Validated ELF ABI metadata for a native shared library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ElfNativeAbiInfo {
    pub elf_class: u8,
    pub endianness: u8,
    pub elf_type: u16,
    pub machine: u16,
}

impl ElfNativeAbiInfo {
    /// Human-readable architecture label for diagnostics.
    pub fn arch_name(&self) -> &'static str {
        match (self.elf_class, self.machine) {
            (ELFCLASS32, EM_386) => "i386",
            (ELFCLASS64, EM_X86_64) => "x86_64",
            (ELFCLASS64, EM_AARCH64) => "aarch64",
            (ELFCLASS32, EM_ARM) => "arm",
            (ELFCLASS64, EM_RISCV) => "riscv64",
            (ELFCLASS32, EM_RISCV) => "riscv32",
            _ => "unknown",
        }
    }
}

/// Host target `(elf_class, endianness, e_machine)` tuple.
pub fn host_elf_abi() -> ElfNativeAbiInfo {
    let endianness = if cfg!(target_endian = "little") {
        ELFDATA2LSB
    } else {
        ELFDATA2MSB
    };
    let (elf_class, machine) = if cfg!(target_arch = "x86_64") {
        (ELFCLASS64, EM_X86_64)
    } else if cfg!(target_arch = "aarch64") {
        (ELFCLASS64, EM_AARCH64)
    } else if cfg!(target_arch = "x86") {
        (ELFCLASS32, EM_386)
    } else if cfg!(target_arch = "arm") {
        (ELFCLASS32, EM_ARM)
    } else if cfg!(target_arch = "riscv64") {
        (ELFCLASS64, EM_RISCV)
    } else {
        (0, 0)
    };
    ElfNativeAbiInfo {
        elf_class,
        endianness,
        elf_type: ET_DYN,
        machine,
    }
}

/// Validate ELF header bytes against the current host ABI before invoking
/// `dlopen`. Cleanly rejects Windows PE/DLL files, mismatched architectures
/// (e.g., i386 on x86_64), non-shared objects, and truncated/invalid files.
pub fn validate_native_elf_bytes(bytes: &[u8]) -> Result<ElfNativeAbiInfo, String> {
    if bytes.len() >= 2 && bytes[0] == b'M' && bytes[1] == b'Z' {
        return Err(
            "Windows PE/DLL binary cannot be loaded natively via dlopen; fall back to emulated PE host"
                .to_string(),
        );
    }
    if bytes.len() < 20 {
        return Err(format!(
            "file is too small ({} bytes) to contain a valid ELF header",
            bytes.len()
        ));
    }
    if bytes[0..4] != ELF_MAGIC {
        return Err("file is not a valid ELF shared library (missing \\x7fELF magic)".to_string());
    }

    let elf_class = bytes[4];
    if elf_class != ELFCLASS32 && elf_class != ELFCLASS64 {
        return Err(format!("unsupported ELF class {elf_class}"));
    }
    let endianness = bytes[5];
    if endianness != ELFDATA2LSB && endianness != ELFDATA2MSB {
        return Err(format!("unsupported ELF data encoding {endianness}"));
    }
    let read_u16 = |offset: usize| -> u16 {
        let pair = [bytes[offset], bytes[offset + 1]];
        if endianness == ELFDATA2LSB {
            u16::from_le_bytes(pair)
        } else {
            u16::from_be_bytes(pair)
        }
    };
    let elf_type = read_u16(16);
    let machine = read_u16(18);
    let info = ElfNativeAbiInfo {
        elf_class,
        endianness,
        elf_type,
        machine,
    };

    if elf_type != ET_DYN {
        return Err(format!(
            "ELF binary is not a shared library (e_type={elf_type}, expected ET_DYN=3)"
        ));
    }

    let host = host_elf_abi();
    if host.elf_class == 0 || host.machine == 0 {
        return Err(
            "native ELF dynamic loading is not supported on this host architecture".to_string(),
        );
    }
    if info.endianness != host.endianness {
        return Err(format!(
            "ELF endianness mismatch (file={}, host={}); cannot load natively",
            info.endianness, host.endianness
        ));
    }
    if info.elf_class != host.elf_class || info.machine != host.machine {
        return Err(format!(
            "ELF ABI mismatch: module is {} (class={}, machine={}), host is {} (class={}, machine={}); fall back to guest emulator",
            info.arch_name(),
            info.elf_class,
            info.machine,
            host.arch_name(),
            host.elf_class,
            host.machine
        ));
    }

    Ok(info)
}

/// Read the first 64 bytes of `path` and validate its ELF header against the
/// host architecture.
pub fn validate_native_elf_file(path: &Path) -> Result<ElfNativeAbiInfo, String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)
        .map_err(|err| format!("failed to open '{}': {err}", path.display()))?;
    let mut header = [0u8; 64];
    let mut read_total = 0usize;
    while read_total < header.len() {
        match file.read(&mut header[read_total..]) {
            Ok(0) => break,
            Ok(n) => read_total += n,
            Err(err) => return Err(format!("failed to read '{}': {err}", path.display())),
        }
    }
    validate_native_elf_bytes(&header[..read_total])
}

/// Dynamically loaded native Linux/Unix Quake II game module (`.so`).
///
/// Closes the underlying `dlopen` handle automatically on [`Drop`].
pub struct NativeQ2Library {
    path: PathBuf,
    abi: ElfNativeAbiInfo,
    #[cfg(unix)]
    handle: *mut c_void,
    #[cfg(unix)]
    get_game_api: *mut c_void,
}

impl std::fmt::Debug for NativeQ2Library {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeQ2Library")
            .field("path", &self.path)
            .field("abi", &self.abi)
            .finish()
    }
}

#[cfg(unix)]
fn take_dlerror() -> String {
    // SAFETY: `dlerror` returns either NULL or a valid NUL-terminated C string
    // owned by the dynamic linker for the calling thread.
    unsafe {
        let err = libc::dlerror();
        if err.is_null() {
            "unknown dynamic linker error".to_string()
        } else {
            std::ffi::CStr::from_ptr(err).to_string_lossy().into_owned()
        }
    }
}

impl NativeQ2Library {
    /// Open a native Linux/Unix Quake II `.so` module and resolve its
    /// `GetGameAPI` entry point.
    ///
    /// Validates the ELF header first so mismatched architectures (e.g., i386)
    /// or Windows PE DLLs fail cleanly with a descriptive fallback error.
    pub fn open(path: &Path) -> Result<Self, String> {
        Self::open_with_symbol(path, "GetGameAPI")
    }

    /// Open a native shared library after ELF ABI validation and resolve a
    /// required entry-point symbol.
    pub fn open_with_symbol(path: &Path, symbol_name: &str) -> Result<Self, String> {
        let abi = validate_native_elf_file(path)?;

        #[cfg(not(unix))]
        {
            let _ = (abi, symbol_name);
            return Err(format!(
                "native .so dynamic loading is unsupported on this platform for '{}'",
                path.display()
            ));
        }

        #[cfg(unix)]
        {
            use std::ffi::CString;
            use std::os::unix::ffi::OsStrExt;

            let c_path = CString::new(path.as_os_str().as_bytes())
                .map_err(|_| format!("library path '{}' contains interior NUL", path.display()))?;
            let c_sym = CString::new(symbol_name)
                .map_err(|_| format!("symbol name '{symbol_name}' contains interior NUL"))?;

            // SAFETY: `c_path` is a valid NUL-terminated path and we validated
            // the ELF header matches the host architecture before calling dlopen.
            let handle =
                unsafe { libc::dlopen(c_path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
            if handle.is_null() {
                return Err(format!(
                    "dlopen('{}') failed: {}",
                    path.display(),
                    take_dlerror()
                ));
            }

            // Clear any stale error before dlsym.
            // SAFETY: calling `dlerror` with no args is always safe.
            unsafe {
                let _ = libc::dlerror();
            }

            // SAFETY: `handle` is non-null from `dlopen` above and `c_sym` is NUL-terminated.
            let sym = unsafe { libc::dlsym(handle, c_sym.as_ptr()) };
            // SAFETY: checking `dlerror` immediately after `dlsym`.
            let err_ptr = unsafe { libc::dlerror() };
            if sym.is_null() || !err_ptr.is_null() {
                let err_msg = if err_ptr.is_null() {
                    format!("symbol '{symbol_name}' resolved to NULL")
                } else {
                    // SAFETY: `err_ptr` is non-null from `dlerror`.
                    unsafe {
                        std::ffi::CStr::from_ptr(err_ptr)
                            .to_string_lossy()
                            .into_owned()
                    }
                };
                // SAFETY: `handle` was returned by `dlopen` and has not been closed yet.
                unsafe {
                    libc::dlclose(handle);
                }
                return Err(format!(
                    "symbol '{symbol_name}' not found in '{}': {err_msg}",
                    path.display()
                ));
            }

            Ok(Self {
                path: path.to_path_buf(),
                abi,
                handle,
                get_game_api: sym,
            })
        }
    }

    /// Resolve an additional exported symbol from this loaded shared library.
    pub fn lookup_symbol(&self, symbol_name: &str) -> Result<*mut c_void, String> {
        #[cfg(not(unix))]
        {
            let _ = symbol_name;
            return Err("native .so dynamic loading is unsupported on this platform".to_string());
        }

        #[cfg(unix)]
        {
            use std::ffi::CString;
            let c_sym = CString::new(symbol_name)
                .map_err(|_| format!("symbol name '{symbol_name}' contains interior NUL"))?;
            // SAFETY: `self.handle` is a live handle owned by `self` and closed only in `Drop`.
            unsafe {
                let _ = libc::dlerror();
                let sym = libc::dlsym(self.handle, c_sym.as_ptr());
                let err_ptr = libc::dlerror();
                if sym.is_null() || !err_ptr.is_null() {
                    let msg = if err_ptr.is_null() {
                        format!("symbol '{symbol_name}' resolved to NULL")
                    } else {
                        std::ffi::CStr::from_ptr(err_ptr)
                            .to_string_lossy()
                            .into_owned()
                    };
                    return Err(format!(
                        "symbol '{symbol_name}' not found in '{}': {msg}",
                        self.path.display()
                    ));
                }
                Ok(sym)
            }
        }
    }

    /// Raw function pointer to the resolved `GetGameAPI` entry point.
    pub fn get_game_api_ptr(&self) -> *mut c_void {
        #[cfg(unix)]
        {
            self.get_game_api
        }
        #[cfg(not(unix))]
        {
            std::ptr::null_mut()
        }
    }

    /// Invoke `GetGameAPI(game_import_t *import) -> game_export_t *`.
    ///
    /// # Safety
    /// Caller must supply a valid ABI-compatible `game_import_t` pointer for
    /// the loaded Quake II game module.
    pub unsafe fn call_get_game_api(&self, import: *mut c_void) -> *mut c_void {
        #[cfg(unix)]
        {
            type GetGameApiFn = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
            // SAFETY: `self.get_game_api` was resolved via `dlsym` for `GetGameAPI`
            // from an ELF shared library matching the host ABI; caller guarantees
            // `import` matches the module's expected `game_import_t` layout.
            unsafe {
                let func: GetGameApiFn = std::mem::transmute(self.get_game_api);
                func(import)
            }
        }
        #[cfg(not(unix))]
        {
            let _ = import;
            std::ptr::null_mut()
        }
    }

    /// Filesystem path of the loaded library.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Validated ELF ABI metadata of the loaded library.
    pub fn abi(&self) -> ElfNativeAbiInfo {
        self.abi
    }
}

impl Drop for NativeQ2Library {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            if !self.handle.is_null() {
                // SAFETY: `self.handle` was obtained from `libc::dlopen` and is
                // closed exactly once here on drop.
                unsafe {
                    libc::dlclose(self.handle);
                }
                self.handle = std::ptr::null_mut();
            }
        }
    }
}

// ===========================================================================
// Native LP64 C ABI structs & trampolines for Q2 Classic (API 3),
// Q2 Rerelease (API 2023), and Q3 Arena (`dllEntry` / `vmMain`).
// ===========================================================================

/// Next rerelease `cvar_t::modified_count` ("changed each time the cvar is
/// changed, but never zero", `rerelease/game.h:199`).
pub fn next_modified_count(current: i32) -> i32 {
    match current.wrapping_add(1) {
        0 => 1,
        next => next,
    }
}

/// Guest gameplay module container formats recognised by header magic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestModuleFormat {
    /// Quake / QuakeWorld `progs.dat` (`PROG_VERSION = 6`).
    QuakeCProgs,
    /// Quake III `.qvm` (`VM_MAGIC = 0x12721444` / `VM_MAGIC_VER2 = 0x12721445`).
    Qvm,
    /// PE32 (`MZ` + `PE\0\0`, optional-header magic `0x10b`).
    Pe32,
    /// PE32+ (`MZ` + `PE\0\0`, optional-header magic `0x20b`).
    Pe64,
    /// ELF `ELFCLASS32`.
    Elf32,
    /// ELF `ELFCLASS64`.
    Elf64,
    Unknown,
}

/// QuakeC `PROG_VERSION` (`quake/WinQuake/pr_comp.h`).
pub const QUAKEC_PROG_VERSION: i32 = 6;
/// Quake III `VM_MAGIC` (`quake-iii-arena/code/qcommon/qfiles.h`).
pub const QVM_MAGIC: u32 = 0x1272_1444;
/// Quake III `VM_MAGIC_VER2` (`ioq3` extension carrying a jump-table length).
pub const QVM_MAGIC_VER2: u32 = 0x1272_1445;

/// Classify a guest module by its header magic so `.so` (`\x7fELF`),
/// Windows DLL (`MZ`), QVM, and QuakeC `progs.dat` artifacts dispatch to the
/// right loader without guessing from file extensions.
pub fn detect_guest_module_format(bytes: &[u8]) -> GuestModuleFormat {
    let le_u32 = |at: usize| -> Option<u32> {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let le_u16 = |at: usize| -> Option<u16> {
        bytes
            .get(at..at + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
    };
    if bytes.len() >= 5 && bytes[0..4] == ELF_MAGIC {
        return match bytes[4] {
            ELFCLASS32 => GuestModuleFormat::Elf32,
            ELFCLASS64 => GuestModuleFormat::Elf64,
            _ => GuestModuleFormat::Unknown,
        };
    }
    if bytes.len() >= 2 && bytes[0] == b'M' && bytes[1] == b'Z' {
        let Some(pe) = le_u32(0x3c).map(|v| v as usize) else {
            return GuestModuleFormat::Unknown;
        };
        if le_u32(pe) != Some(0x0000_4550) {
            return GuestModuleFormat::Unknown;
        }
        return match le_u16(pe + 24) {
            Some(0x10b) => GuestModuleFormat::Pe32,
            Some(0x20b) => GuestModuleFormat::Pe64,
            _ => GuestModuleFormat::Unknown,
        };
    }
    match le_u32(0) {
        Some(QVM_MAGIC) | Some(QVM_MAGIC_VER2) => return GuestModuleFormat::Qvm,
        Some(v) if v as i32 == QUAKEC_PROG_VERSION && bytes.len() >= 60 => {
            return GuestModuleFormat::QuakeCProgs
        }
        _ => {}
    }
    GuestModuleFormat::Unknown
}

/// Classic Quake II API version (`GAME_API_VERSION = 3` in `quake-2/game/game.h`).
pub const Q2_CLASSIC_API_VERSION: c_int = 3;
/// Quake II Rerelease API version (`GAME_API_VERSION = 2023` in `rerelease/game.h`).
pub const Q2_RERELEASE_API_VERSION: c_int = 2023;

/// `cplane_t` (`quake-2/game/q_shared.h:406-412`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ClassicCplaneC {
    pub normal: [f32; 3],
    pub dist: f32,
    pub plane_type: u8,
    pub signbits: u8,
    pub pad: [u8; 2],
}

/// `csurface_t` (`quake-2/game/q_shared.h:431-436`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ClassicCsurfaceC {
    pub name: [c_char; 16],
    pub flags: c_int,
    pub value: c_int,
}

/// `trace_t` (`quake-2/game/q_shared.h:445-455`).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ClassicTraceC {
    pub allsolid: c_int,
    pub startsolid: c_int,
    pub fraction: f32,
    pub endpos: [f32; 3],
    pub plane: ClassicCplaneC,
    pub surface: *mut ClassicCsurfaceC,
    pub contents: c_int,
    pub ent: *mut c_void,
}

impl Default for ClassicTraceC {
    fn default() -> Self {
        Self {
            allsolid: 0,
            startsolid: 0,
            fraction: 1.0,
            endpos: [0.0; 3],
            plane: ClassicCplaneC::default(),
            surface: std::ptr::null_mut(),
            contents: 0,
            ent: std::ptr::null_mut(),
        }
    }
}

/// `cvar_t` (`quake-2/game/q_shared.h:316-325`).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ClassicCvarC {
    pub name: *mut c_char,
    pub string: *mut c_char,
    pub latched_string: *mut c_char,
    pub flags: c_int,
    pub modified: c_int,
    pub value: f32,
    pub next: *mut ClassicCvarC,
}

/// `usercmd_t` (`quake-2/game/q_shared.h`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ClassicUsercmdC {
    pub msec: u8,
    pub buttons: u8,
    pub angles: [i16; 3],
    pub forwardmove: i16,
    pub sidemove: i16,
    pub upmove: i16,
    pub impulse: u8,
    pub lightlevel: u8,
}

// Classic API 3 layout asserts (`quake-2/game/q_shared.h`).
const _: () = assert!(std::mem::size_of::<ClassicCplaneC>() == 20);
const _: () = assert!(std::mem::size_of::<ClassicCsurfaceC>() == 24);
const _: () = assert!(std::mem::size_of::<ClassicUsercmdC>() == 16);
const _: () = assert!(std::mem::offset_of!(ClassicUsercmdC, forwardmove) == 8);
const _: () = assert!(std::mem::offset_of!(ClassicUsercmdC, impulse) == 14);
const _: () = assert!(std::mem::offset_of!(ClassicTraceC, fraction) == 8);
const _: () = assert!(std::mem::offset_of!(ClassicTraceC, endpos) == 12);
const _: () = assert!(std::mem::offset_of!(ClassicTraceC, plane) == 24);
#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<ClassicTraceC>() == 72);
    assert!(std::mem::offset_of!(ClassicTraceC, surface) == 48);
    assert!(std::mem::offset_of!(ClassicTraceC, contents) == 56);
    assert!(std::mem::offset_of!(ClassicTraceC, ent) == 64);
    assert!(std::mem::size_of::<ClassicCvarC>() == 48);
    assert!(std::mem::offset_of!(ClassicCvarC, modified) == 28);
    assert!(std::mem::offset_of!(ClassicCvarC, value) == 32);
    assert!(std::mem::offset_of!(ClassicCvarC, next) == 40);
};
#[cfg(target_pointer_width = "32")]
const _: () = {
    assert!(std::mem::size_of::<ClassicTraceC>() == 56);
    assert!(std::mem::offset_of!(ClassicTraceC, surface) == 44);
    assert!(std::mem::offset_of!(ClassicTraceC, contents) == 48);
    assert!(std::mem::offset_of!(ClassicTraceC, ent) == 52);
    assert!(std::mem::size_of::<ClassicCvarC>() == 28);
};

/// Rerelease `csurface_t` (`quake2-rerelease-dll/rerelease/game.h:333-342`).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RereleaseCsurfaceC {
    pub name: [c_char; 32],
    pub flags: u32,
    pub value: i32,
    pub id: u32,
    pub material: [c_char; 16],
}

/// Rerelease `trace_t` (`quake2-rerelease-dll/rerelease/game.h:345-359`):
/// 96 bytes on LP64 / LLP64.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RereleaseTraceC {
    pub allsolid: bool,
    pub startsolid: bool,
    pub fraction: f32,
    pub endpos: [f32; 3],
    pub plane: ClassicCplaneC,
    pub surface: *mut RereleaseCsurfaceC,
    pub contents: i32,
    pub ent: *mut c_void,
    pub plane2: ClassicCplaneC,
    pub surface2: *mut RereleaseCsurfaceC,
}

impl Default for RereleaseTraceC {
    fn default() -> Self {
        Self {
            allsolid: false,
            startsolid: false,
            fraction: 1.0,
            endpos: [0.0; 3],
            plane: ClassicCplaneC::default(),
            surface: std::ptr::null_mut(),
            contents: 0,
            ent: std::ptr::null_mut(),
            plane2: ClassicCplaneC::default(),
            surface2: std::ptr::null_mut(),
        }
    }
}

/// Rerelease `cvar_t` (`quake2-rerelease-dll/rerelease/game.h:193-203`):
/// 56 bytes on 64-bit, `modified_count` never zero, `integer` at +48.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RereleaseCvarC {
    pub name: *mut c_char,
    pub string: *mut c_char,
    pub latched_string: *mut c_char,
    pub flags: u32,
    pub modified_count: i32,
    pub value: f32,
    pub next: *mut RereleaseCvarC,
    pub integer: i32,
}

/// Rerelease `usercmd_t` (`quake2-rerelease-dll/rerelease/game.h:431-438`): 28 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RereleaseUsercmdC {
    pub msec: u8,
    pub buttons: u8,
    pub angles: [f32; 3],
    pub forwardmove: f32,
    pub sidemove: f32,
    pub server_frame: u32,
}

const _: () = {
    assert!(std::mem::size_of::<RereleaseCsurfaceC>() == 60);
    assert!(std::mem::size_of::<RereleaseUsercmdC>() == 28);
    assert!(std::mem::offset_of!(RereleaseUsercmdC, buttons) == 1);
    assert!(std::mem::offset_of!(RereleaseUsercmdC, angles) == 4);
    assert!(std::mem::offset_of!(RereleaseUsercmdC, forwardmove) == 16);
    assert!(std::mem::offset_of!(RereleaseUsercmdC, sidemove) == 20);
    assert!(std::mem::offset_of!(RereleaseUsercmdC, server_frame) == 24);
    assert!(std::mem::offset_of!(RereleaseTraceC, allsolid) == 0);
    assert!(std::mem::offset_of!(RereleaseTraceC, startsolid) == 1);
    assert!(std::mem::offset_of!(RereleaseTraceC, fraction) == 4);
    assert!(std::mem::offset_of!(RereleaseTraceC, endpos) == 8);
    assert!(std::mem::offset_of!(RereleaseTraceC, plane) == 20);
};
#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<RereleaseTraceC>() == 96);
    assert!(std::mem::offset_of!(RereleaseTraceC, surface) == 40);
    assert!(std::mem::offset_of!(RereleaseTraceC, contents) == 48);
    assert!(std::mem::offset_of!(RereleaseTraceC, ent) == 56);
    assert!(std::mem::offset_of!(RereleaseTraceC, plane2) == 64);
    assert!(std::mem::offset_of!(RereleaseTraceC, surface2) == 88);
    assert!(std::mem::size_of::<RereleaseCvarC>() == 56);
    assert!(std::mem::offset_of!(RereleaseCvarC, flags) == 24);
    assert!(std::mem::offset_of!(RereleaseCvarC, modified_count) == 28);
    assert!(std::mem::offset_of!(RereleaseCvarC, value) == 32);
    assert!(std::mem::offset_of!(RereleaseCvarC, next) == 40);
    assert!(std::mem::offset_of!(RereleaseCvarC, integer) == 48);
};

/// Classic Quake II `game_import_t` (44 function pointers, exact LP64 layout
/// from `quake-2/game/game.h:121-195`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ClassicGameImportC {
    pub bprintf: Option<unsafe extern "C" fn(c_int, *const c_char, ...)>,
    pub dprintf: Option<unsafe extern "C" fn(*const c_char, ...)>,
    pub cprintf: Option<unsafe extern "C" fn(*mut c_void, c_int, *const c_char, ...)>,
    pub centerprintf: Option<unsafe extern "C" fn(*mut c_void, *const c_char, ...)>,
    pub sound: Option<unsafe extern "C" fn(*mut c_void, c_int, c_int, f32, f32, f32)>,
    pub positioned_sound:
        Option<unsafe extern "C" fn(*const f32, *mut c_void, c_int, c_int, f32, f32, f32)>,
    pub configstring: Option<unsafe extern "C" fn(c_int, *const c_char)>,
    pub error: Option<unsafe extern "C" fn(*const c_char, ...)>,
    pub modelindex: Option<unsafe extern "C" fn(*const c_char) -> c_int>,
    pub soundindex: Option<unsafe extern "C" fn(*const c_char) -> c_int>,
    pub imageindex: Option<unsafe extern "C" fn(*const c_char) -> c_int>,
    pub setmodel: Option<unsafe extern "C" fn(*mut c_void, *const c_char)>,
    pub trace: Option<
        unsafe extern "C" fn(
            *const f32,
            *const f32,
            *const f32,
            *const f32,
            *mut c_void,
            c_int,
        ) -> ClassicTraceC,
    >,
    pub pointcontents: Option<unsafe extern "C" fn(*const f32) -> c_int>,
    pub in_pvs: Option<unsafe extern "C" fn(*const f32, *const f32) -> c_int>,
    pub in_phs: Option<unsafe extern "C" fn(*const f32, *const f32) -> c_int>,
    pub set_area_portal_state: Option<unsafe extern "C" fn(c_int, c_int)>,
    pub areas_connected: Option<unsafe extern "C" fn(c_int, c_int) -> c_int>,
    pub linkentity: Option<unsafe extern "C" fn(*mut c_void)>,
    pub unlinkentity: Option<unsafe extern "C" fn(*mut c_void)>,
    pub box_edicts: Option<
        unsafe extern "C" fn(*const f32, *const f32, *mut *mut c_void, c_int, c_int) -> c_int,
    >,
    pub pmove: Option<unsafe extern "C" fn(*mut c_void)>,
    pub multicast: Option<unsafe extern "C" fn(*const f32, c_int)>,
    pub unicast: Option<unsafe extern "C" fn(*mut c_void, c_int)>,
    pub write_char: Option<unsafe extern "C" fn(c_int)>,
    pub write_byte: Option<unsafe extern "C" fn(c_int)>,
    pub write_short: Option<unsafe extern "C" fn(c_int)>,
    pub write_long: Option<unsafe extern "C" fn(c_int)>,
    pub write_float: Option<unsafe extern "C" fn(f32)>,
    pub write_string: Option<unsafe extern "C" fn(*const c_char)>,
    pub write_position: Option<unsafe extern "C" fn(*const f32)>,
    pub write_dir: Option<unsafe extern "C" fn(*const f32)>,
    pub write_angle: Option<unsafe extern "C" fn(f32)>,
    pub tag_malloc: Option<unsafe extern "C" fn(c_int, c_int) -> *mut c_void>,
    pub tag_free: Option<unsafe extern "C" fn(*mut c_void)>,
    pub free_tags: Option<unsafe extern "C" fn(c_int)>,
    pub cvar:
        Option<unsafe extern "C" fn(*const c_char, *const c_char, c_int) -> *mut ClassicCvarC>,
    pub cvar_set: Option<unsafe extern "C" fn(*const c_char, *const c_char) -> *mut ClassicCvarC>,
    pub cvar_forceset:
        Option<unsafe extern "C" fn(*const c_char, *const c_char) -> *mut ClassicCvarC>,
    pub argc: Option<unsafe extern "C" fn() -> c_int>,
    pub argv: Option<unsafe extern "C" fn(c_int) -> *const c_char>,
    pub args: Option<unsafe extern "C" fn() -> *const c_char>,
    pub add_command_string: Option<unsafe extern "C" fn(*const c_char)>,
    pub debug_graph: Option<unsafe extern "C" fn(f32, c_int)>,
}

/// Classic Quake II `game_export_t` (exact LP64 layout from `quake-2/game/game.h:200-252`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ClassicGameExportC {
    pub apiversion: c_int,
    pub init: Option<unsafe extern "C" fn()>,
    pub shutdown: Option<unsafe extern "C" fn()>,
    pub spawn_entities: Option<unsafe extern "C" fn(*const c_char, *const c_char, *const c_char)>,
    pub write_game: Option<unsafe extern "C" fn(*const c_char, c_int)>,
    pub read_game: Option<unsafe extern "C" fn(*const c_char)>,
    pub write_level: Option<unsafe extern "C" fn(*const c_char)>,
    pub read_level: Option<unsafe extern "C" fn(*const c_char)>,
    pub client_connect: Option<unsafe extern "C" fn(*mut c_void, *mut c_char) -> c_int>,
    pub client_begin: Option<unsafe extern "C" fn(*mut c_void)>,
    pub client_userinfo_changed: Option<unsafe extern "C" fn(*mut c_void, *mut c_char)>,
    pub client_disconnect: Option<unsafe extern "C" fn(*mut c_void)>,
    pub client_command: Option<unsafe extern "C" fn(*mut c_void)>,
    pub client_think: Option<unsafe extern "C" fn(*mut c_void, *mut ClassicUsercmdC)>,
    pub run_frame: Option<unsafe extern "C" fn()>,
    pub server_command: Option<unsafe extern "C" fn()>,
    pub edicts: *mut c_void,
    pub edict_size: c_int,
    pub num_edicts: c_int,
    pub max_edicts: c_int,
}

impl ClassicGameExportC {
    /// Compute the authentic `ge->edicts + slot * ge->edict_size` pointer for a
    /// client/entity slot, validating non-null `edicts`, `edict_size > 0`, and
    /// `0 <= slot < max_edicts`.
    pub fn edict_ptr(&self, slot: i32) -> Result<*mut c_void, String> {
        if self.edicts.is_null() {
            return Err("game_export_t.edicts is NULL".to_string());
        }
        if self.edict_size <= 0 {
            return Err(format!(
                "invalid game_export_t.edict_size {}",
                self.edict_size
            ));
        }
        if slot < 0 || slot >= self.max_edicts {
            return Err(format!(
                "edict slot {slot} out of range (max_edicts={})",
                self.max_edicts
            ));
        }
        let offset = (slot as usize)
            .checked_mul(self.edict_size as usize)
            .ok_or_else(|| "edict pointer offset overflow".to_string())?;
        // SAFETY: `self.edicts` points to an array of `max_edicts` elements each
        // of size `edict_size` allocated by the game module during Init.
        Ok(unsafe { (self.edicts as *mut u8).add(offset) as *mut c_void })
    }
}

/// Quake II Rerelease `game_import_t` (exact LP64 layout from
/// `quake2-rerelease-dll/rerelease/game.h:1876-2025`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RereleaseGameImportC {
    pub tick_rate: u32,
    pub frame_time_s: f32,
    pub frame_time_ms: u32,
    pub broadcast_print: Option<unsafe extern "C" fn(c_int, *const c_char)>,
    pub com_print: Option<unsafe extern "C" fn(*const c_char)>,
    pub client_print: Option<unsafe extern "C" fn(*mut c_void, c_int, *const c_char)>,
    pub center_print: Option<unsafe extern "C" fn(*mut c_void, *const c_char)>,
    /// `sound(ent, soundchan_t channel /* uint8_t */, soundindex, volume, attenuation, timeofs)`.
    pub sound: Option<unsafe extern "C" fn(*mut c_void, u8, c_int, f32, f32, f32)>,
    pub positioned_sound:
        Option<unsafe extern "C" fn(*const f32, *mut c_void, u8, c_int, f32, f32, f32)>,
    pub local_sound: Option<
        unsafe extern "C" fn(*mut c_void, *const f32, *mut c_void, u8, c_int, f32, f32, f32, u32),
    >,
    pub configstring: Option<unsafe extern "C" fn(c_int, *const c_char)>,
    pub get_configstring: Option<unsafe extern "C" fn(c_int) -> *const c_char>,
    pub com_error: Option<unsafe extern "C" fn(*const c_char)>,
    pub modelindex: Option<unsafe extern "C" fn(*const c_char) -> c_int>,
    pub soundindex: Option<unsafe extern "C" fn(*const c_char) -> c_int>,
    pub imageindex: Option<unsafe extern "C" fn(*const c_char) -> c_int>,
    pub setmodel: Option<unsafe extern "C" fn(*mut c_void, *const c_char)>,
    pub trace: Option<
        unsafe extern "C" fn(
            *const f32,
            *const f32,
            *const f32,
            *const f32,
            *const c_void,
            c_int,
        ) -> RereleaseTraceC,
    >,
    pub clip: Option<
        unsafe extern "C" fn(
            *mut c_void,
            *const f32,
            *const f32,
            *const f32,
            *const f32,
            c_int,
        ) -> RereleaseTraceC,
    >,
    pub pointcontents: Option<unsafe extern "C" fn(*const f32) -> c_int>,
    pub in_pvs: Option<unsafe extern "C" fn(*const f32, *const f32, bool) -> bool>,
    pub in_phs: Option<unsafe extern "C" fn(*const f32, *const f32, bool) -> bool>,
    pub set_area_portal_state: Option<unsafe extern "C" fn(c_int, bool)>,
    pub areas_connected: Option<unsafe extern "C" fn(c_int, c_int) -> bool>,
    pub linkentity: Option<unsafe extern "C" fn(*mut c_void)>,
    pub unlinkentity: Option<unsafe extern "C" fn(*mut c_void)>,
    pub box_edicts: Option<
        unsafe extern "C" fn(
            *const f32,
            *const f32,
            *mut *mut c_void,
            usize,
            c_int,
            *const c_void,
            *mut c_void,
        ) -> usize,
    >,
    pub multicast: Option<unsafe extern "C" fn(*const f32, c_int, bool)>,
    pub unicast: Option<unsafe extern "C" fn(*mut c_void, bool, u32)>,
    pub write_char: Option<unsafe extern "C" fn(c_int)>,
    pub write_byte: Option<unsafe extern "C" fn(c_int)>,
    pub write_short: Option<unsafe extern "C" fn(c_int)>,
    pub write_long: Option<unsafe extern "C" fn(c_int)>,
    pub write_float: Option<unsafe extern "C" fn(f32)>,
    pub write_string: Option<unsafe extern "C" fn(*const c_char)>,
    pub write_position: Option<unsafe extern "C" fn(*const f32)>,
    pub write_dir: Option<unsafe extern "C" fn(*const f32)>,
    pub write_angle: Option<unsafe extern "C" fn(f32)>,
    pub write_entity: Option<unsafe extern "C" fn(*const c_void)>,
    pub tag_malloc: Option<unsafe extern "C" fn(usize, c_int) -> *mut c_void>,
    pub tag_free: Option<unsafe extern "C" fn(*mut c_void)>,
    pub free_tags: Option<unsafe extern "C" fn(c_int)>,
    pub cvar:
        Option<unsafe extern "C" fn(*const c_char, *const c_char, u32) -> *mut RereleaseCvarC>,
    pub cvar_set: Option<unsafe extern "C" fn(*const c_char, *const c_char) -> *mut RereleaseCvarC>,
    pub cvar_forceset:
        Option<unsafe extern "C" fn(*const c_char, *const c_char) -> *mut RereleaseCvarC>,
    pub argc: Option<unsafe extern "C" fn() -> c_int>,
    pub argv: Option<unsafe extern "C" fn(c_int) -> *const c_char>,
    pub args: Option<unsafe extern "C" fn() -> *const c_char>,
    pub add_command_string: Option<unsafe extern "C" fn(*const c_char)>,
    pub debug_graph: Option<unsafe extern "C" fn(f32, c_int)>,
    pub get_extension: Option<unsafe extern "C" fn(*const c_char) -> *mut c_void>,
    pub bot_register_edict: Option<unsafe extern "C" fn(*const c_void)>,
    pub bot_unregister_edict: Option<unsafe extern "C" fn(*const c_void)>,
    pub bot_move_to_point: Option<unsafe extern "C" fn(*const c_void, *const f32, f32) -> c_int>,
    pub bot_follow_actor: Option<unsafe extern "C" fn(*const c_void, *const c_void) -> c_int>,
    pub get_path_to_goal: Option<unsafe extern "C" fn(*const c_void, *mut c_void) -> bool>,
    pub loc_print: Option<
        unsafe extern "C" fn(*mut c_void, c_int, *const c_char, *const *const c_char, usize),
    >,
    pub draw_line: Option<unsafe extern "C" fn(*const f32, *const f32, *const u32, f32, bool)>,
    pub draw_point: Option<unsafe extern "C" fn(*const f32, f32, *const u32, f32, bool)>,
    pub draw_circle: Option<unsafe extern "C" fn(*const f32, f32, *const u32, f32, bool)>,
    pub draw_bounds: Option<unsafe extern "C" fn(*const f32, *const f32, *const u32, f32, bool)>,
    pub draw_sphere: Option<unsafe extern "C" fn(*const f32, f32, *const u32, f32, bool)>,
    pub draw_oriented_world_text:
        Option<unsafe extern "C" fn(*const f32, *const c_char, *const u32, f32, f32, bool)>,
    pub draw_static_world_text: Option<
        unsafe extern "C" fn(*const f32, *const f32, *const c_char, *const u32, f32, f32, bool),
    >,
    pub draw_cylinder: Option<unsafe extern "C" fn(*const f32, f32, f32, *const u32, f32, bool)>,
    pub draw_ray:
        Option<unsafe extern "C" fn(*const f32, *const f32, f32, f32, *const u32, f32, bool)>,
    pub draw_arrow: Option<
        unsafe extern "C" fn(*const f32, *const f32, f32, *const u32, *const u32, f32, bool),
    >,
    pub report_match_details_multicast: Option<unsafe extern "C" fn(bool)>,
    pub server_frame: Option<unsafe extern "C" fn() -> u32>,
    pub send_to_clipboard: Option<unsafe extern "C" fn(*const c_char)>,
    pub info_value_for_key:
        Option<unsafe extern "C" fn(*const c_char, *const c_char, *mut c_char, usize) -> usize>,
    pub info_remove_key: Option<unsafe extern "C" fn(*mut c_char, *const c_char) -> bool>,
    pub info_set_value_for_key:
        Option<unsafe extern "C" fn(*mut c_char, *const c_char, *const c_char) -> bool>,
}

/// Quake II Rerelease `game_export_t` (exact LP64 layout from
/// `quake2-rerelease-dll/rerelease/game.h:2059-2150`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RereleaseGameExportC {
    pub apiversion: c_int,
    pub pre_init: Option<unsafe extern "C" fn()>,
    pub init: Option<unsafe extern "C" fn()>,
    pub shutdown: Option<unsafe extern "C" fn()>,
    pub spawn_entities: Option<unsafe extern "C" fn(*const c_char, *const c_char, *const c_char)>,
    pub write_game_json: Option<unsafe extern "C" fn(bool, *mut usize) -> *mut c_char>,
    pub read_game_json: Option<unsafe extern "C" fn(*const c_char)>,
    pub write_level_json: Option<unsafe extern "C" fn(bool, *mut usize) -> *mut c_char>,
    pub read_level_json: Option<unsafe extern "C" fn(*const c_char)>,
    pub can_save: Option<unsafe extern "C" fn() -> bool>,
    pub client_choose_slot: Option<
        unsafe extern "C" fn(
            *const c_char,
            *const c_char,
            bool,
            *mut *mut c_void,
            usize,
            bool,
        ) -> *mut c_void,
    >,
    pub client_connect:
        Option<unsafe extern "C" fn(*mut c_void, *mut c_char, *const c_char, bool) -> bool>,
    pub client_begin: Option<unsafe extern "C" fn(*mut c_void)>,
    pub client_userinfo_changed: Option<unsafe extern "C" fn(*mut c_void, *const c_char)>,
    pub client_disconnect: Option<unsafe extern "C" fn(*mut c_void)>,
    pub client_command: Option<unsafe extern "C" fn(*mut c_void)>,
    pub client_think: Option<unsafe extern "C" fn(*mut c_void, *mut RereleaseUsercmdC)>,
    pub run_frame: Option<unsafe extern "C" fn(bool)>,
    pub prep_frame: Option<unsafe extern "C" fn()>,
    pub server_command: Option<unsafe extern "C" fn()>,
    pub edicts: *mut c_void,
    pub edict_size: usize,
    pub num_edicts: u32,
    pub max_edicts: u32,
    pub server_flags: u32,
    pub pmove: Option<unsafe extern "C" fn(*mut c_void)>,
    pub get_extension: Option<unsafe extern "C" fn(*const c_char) -> *mut c_void>,
    pub bot_set_weapon: Option<unsafe extern "C" fn(*mut c_void, c_int, bool)>,
    pub bot_trigger_edict: Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>,
    pub bot_use_item: Option<unsafe extern "C" fn(*mut c_void, i32)>,
    pub bot_get_item_id: Option<unsafe extern "C" fn(*const c_char) -> i32>,
    pub edict_force_look_at_point: Option<unsafe extern "C" fn(*mut c_void, *const f32)>,
    pub bot_picked_up_item: Option<unsafe extern "C" fn(*mut c_void, *mut c_void) -> bool>,
    pub entity_is_visible_to_player: Option<unsafe extern "C" fn(*mut c_void, *mut c_void) -> bool>,
    pub get_shadow_light_data: Option<unsafe extern "C" fn(i32) -> *const c_void>,
}

impl RereleaseGameExportC {
    /// Compute the authentic `ge->edicts + slot * ge->edict_size` pointer.
    pub fn edict_ptr(&self, slot: u32) -> Result<*mut c_void, String> {
        if self.edicts.is_null() {
            return Err("rerelease game_export_t.edicts is NULL".to_string());
        }
        if self.edict_size == 0 {
            return Err("invalid rerelease game_export_t.edict_size 0".to_string());
        }
        if slot >= self.max_edicts {
            return Err(format!(
                "edict slot {slot} out of range (max_edicts={})",
                self.max_edicts
            ));
        }
        let offset = (slot as usize)
            .checked_mul(self.edict_size)
            .ok_or_else(|| "edict pointer offset overflow".to_string())?;
        // SAFETY: `self.edicts` points to an array of `max_edicts` elements each
        // of size `edict_size` owned by the loaded rerelease game module.
        Ok(unsafe { (self.edicts as *mut u8).add(offset) as *mut c_void })
    }
}

/// Thread-local backing state for the default native `.so` Q2 C trampolines
/// (`TagMalloc`/`TagFree`/`FreeTags`, `cvar`, `configstring`, `*index`, logs).
struct NativeQ2TrampolineState {
    allocations: Vec<(usize, c_int, Vec<u8>)>,
    cvars: std::collections::HashMap<String, Box<OwnedCvar>>,
    rerelease_cvars: std::collections::HashMap<String, Box<OwnedRereleaseCvar>>,
    configstrings: std::collections::HashMap<c_int, CString>,
    models: Vec<String>,
    sounds: Vec<String>,
    images: Vec<String>,
    commands: Vec<String>,
    logs: Vec<String>,
    empty_cstr: CString,
    server_frame: u32,
}

struct OwnedCvar {
    record: ClassicCvarC,
    _name: CString,
    string: CString,
}

struct OwnedRereleaseCvar {
    record: RereleaseCvarC,
    _name: CString,
    string: CString,
}

fn cvar_cstring(text: &str) -> CString {
    CString::new(text).unwrap_or_else(|_| CString::new(text.replace('\0', "")).unwrap_or_default())
}

/// `atof` semantics used by `Cvar_Get` / `Cvar_Set2` (`quake-2/qcommon/cvar.c`).
fn cvar_atof(text: &str) -> f32 {
    text.trim().parse::<f32>().unwrap_or(0.0)
}

impl Default for NativeQ2TrampolineState {
    fn default() -> Self {
        Self {
            allocations: Vec::new(),
            cvars: std::collections::HashMap::new(),
            rerelease_cvars: std::collections::HashMap::new(),
            configstrings: std::collections::HashMap::new(),
            models: Vec::new(),
            sounds: Vec::new(),
            images: Vec::new(),
            commands: Vec::new(),
            logs: Vec::new(),
            empty_cstr: CString::new("").expect("empty cstr"),
            server_frame: 0,
        }
    }
}

impl NativeQ2TrampolineState {
    fn tag_malloc(&mut self, size: usize, tag: c_int) -> *mut c_void {
        let mut buf = vec![0u8; size.max(1)];
        let ptr = buf.as_mut_ptr() as usize;
        self.allocations.push((ptr, tag, buf));
        ptr as *mut c_void
    }

    fn tag_free(&mut self, block: *mut c_void) {
        if block.is_null() {
            return;
        }
        let target = block as usize;
        if let Some(pos) = self.allocations.iter().position(|(p, _, _)| *p == target) {
            self.allocations.swap_remove(pos);
        }
    }

    fn free_tags(&mut self, tag: c_int) {
        self.allocations.retain(|(_, t, _)| *t != tag);
    }

    /// Classic `Cvar_Get` (`quake-2/qcommon/cvar.c:127-172`): an existing cvar
    /// only gains `flags`; a new one starts with `modified = true`.
    fn cvar_get(&mut self, name: &str, value: Option<&str>, flags: c_int) -> *mut ClassicCvarC {
        if let Some(existing) = self.cvars.get_mut(name) {
            existing.record.flags |= flags;
            return &mut existing.record as *mut ClassicCvarC;
        }
        let Some(value) = value else {
            return std::ptr::null_mut();
        };
        let head = self
            .cvars
            .values_mut()
            .map(|c| &mut c.record as *mut ClassicCvarC)
            .next()
            .unwrap_or(std::ptr::null_mut());
        let c_name = cvar_cstring(name);
        let c_val = cvar_cstring(value);
        let mut owned = Box::new(OwnedCvar {
            record: ClassicCvarC {
                name: c_name.as_ptr() as *mut c_char,
                string: c_val.as_ptr() as *mut c_char,
                latched_string: std::ptr::null_mut(),
                flags,
                modified: 1,
                value: cvar_atof(value),
                next: head,
            },
            _name: c_name,
            string: c_val,
        });
        let ptr = &mut owned.record as *mut ClassicCvarC;
        self.cvars.insert(name.to_string(), owned);
        ptr
    }

    /// Classic `Cvar_Set2`: unchanged strings leave `modified` untouched.
    fn cvar_set(&mut self, name: &str, value: &str) -> *mut ClassicCvarC {
        let Some(existing) = self.cvars.get_mut(name) else {
            return self.cvar_get(name, Some(value), 0);
        };
        if existing.string.as_bytes() != value.as_bytes() {
            existing.string = cvar_cstring(value);
            existing.record.string = existing.string.as_ptr() as *mut c_char;
            existing.record.value = cvar_atof(value);
            existing.record.modified = 1;
        }
        &mut existing.record as *mut ClassicCvarC
    }

    /// Rerelease `Cvar_Get`: new cvars start with `modified_count = 1`
    /// ("never zero", `rerelease/game.h:199`).
    fn rerelease_cvar_get(
        &mut self,
        name: &str,
        value: Option<&str>,
        flags: u32,
    ) -> *mut RereleaseCvarC {
        if let Some(existing) = self.rerelease_cvars.get_mut(name) {
            existing.record.flags |= flags;
            return &mut existing.record as *mut RereleaseCvarC;
        }
        let Some(value) = value else {
            return std::ptr::null_mut();
        };
        let head = self
            .rerelease_cvars
            .values_mut()
            .map(|c| &mut c.record as *mut RereleaseCvarC)
            .next()
            .unwrap_or(std::ptr::null_mut());
        let c_name = cvar_cstring(name);
        let c_val = cvar_cstring(value);
        let parsed = cvar_atof(value);
        let mut owned = Box::new(OwnedRereleaseCvar {
            record: RereleaseCvarC {
                name: c_name.as_ptr() as *mut c_char,
                string: c_val.as_ptr() as *mut c_char,
                latched_string: std::ptr::null_mut(),
                flags,
                modified_count: 1,
                value: parsed,
                next: head,
                integer: parsed as i32,
            },
            _name: c_name,
            string: c_val,
        });
        let ptr = &mut owned.record as *mut RereleaseCvarC;
        self.rerelease_cvars.insert(name.to_string(), owned);
        ptr
    }

    /// Rerelease `Cvar_Set`: every value change increments `modified_count`
    /// (skipping zero on wrap) and refreshes `value` / `integer`.
    fn rerelease_cvar_set(&mut self, name: &str, value: &str) -> *mut RereleaseCvarC {
        let Some(existing) = self.rerelease_cvars.get_mut(name) else {
            return self.rerelease_cvar_get(name, Some(value), 0);
        };
        if existing.string.as_bytes() != value.as_bytes() {
            existing.string = cvar_cstring(value);
            existing.record.string = existing.string.as_ptr() as *mut c_char;
            let parsed = cvar_atof(value);
            existing.record.value = parsed;
            existing.record.integer = parsed as i32;
            existing.record.modified_count = next_modified_count(existing.record.modified_count);
        }
        &mut existing.record as *mut RereleaseCvarC
    }

    fn intern_index(table: &mut Vec<String>, name: &str) -> c_int {
        if name.is_empty() {
            return 0;
        }
        if let Some(idx) = table.iter().position(|s| s == name) {
            return (idx + 1) as c_int;
        }
        table.push(name.to_string());
        table.len() as c_int
    }
}

thread_local! {
    static NATIVE_Q2_STATE: RefCell<NativeQ2TrampolineState> =
        RefCell::new(NativeQ2TrampolineState::default());
}

unsafe fn cstr_to_string(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    // SAFETY: caller guarantees `ptr` is a valid NUL-terminated C string when non-null.
    unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned()
}

unsafe extern "C" fn tramp_bprintf(_level: c_int, fmt: *const c_char) {
    let text = unsafe { cstr_to_string(fmt) };
    NATIVE_Q2_STATE.with(|s| s.borrow_mut().logs.push(text));
}
unsafe extern "C" fn tramp_dprintf(fmt: *const c_char) {
    let text = unsafe { cstr_to_string(fmt) };
    NATIVE_Q2_STATE.with(|s| s.borrow_mut().logs.push(text));
}
unsafe extern "C" fn tramp_cprintf(_ent: *mut c_void, _level: c_int, fmt: *const c_char) {
    let text = unsafe { cstr_to_string(fmt) };
    NATIVE_Q2_STATE.with(|s| s.borrow_mut().logs.push(text));
}
unsafe extern "C" fn tramp_centerprintf(_ent: *mut c_void, fmt: *const c_char) {
    let text = unsafe { cstr_to_string(fmt) };
    NATIVE_Q2_STATE.with(|s| s.borrow_mut().logs.push(text));
}
unsafe extern "C" fn tramp_sound(_: *mut c_void, _: c_int, _: c_int, _: f32, _: f32, _: f32) {}
unsafe extern "C" fn tramp_positioned_sound(
    _: *const f32,
    _: *mut c_void,
    _: c_int,
    _: c_int,
    _: f32,
    _: f32,
    _: f32,
) {
}
unsafe extern "C" fn tramp_sound_rerelease(
    _: *mut c_void,
    _: u8,
    _: c_int,
    _: f32,
    _: f32,
    _: f32,
) {
}
unsafe extern "C" fn tramp_positioned_sound_rerelease(
    _: *const f32,
    _: *mut c_void,
    _: u8,
    _: c_int,
    _: f32,
    _: f32,
    _: f32,
) {
}
unsafe extern "C" fn tramp_local_sound(
    _: *mut c_void,
    _: *const f32,
    _: *mut c_void,
    _: u8,
    _: c_int,
    _: f32,
    _: f32,
    _: f32,
    _: u32,
) {
}
unsafe extern "C" fn tramp_configstring(num: c_int, string: *const c_char) {
    let text = unsafe { cstr_to_string(string) };
    let cs = CString::new(text).unwrap_or_else(|_| CString::new("").unwrap());
    NATIVE_Q2_STATE.with(|s| {
        s.borrow_mut().configstrings.insert(num, cs);
    });
}
unsafe extern "C" fn tramp_get_configstring(num: c_int) -> *const c_char {
    NATIVE_Q2_STATE.with(|s| {
        let borrow = s.borrow();
        borrow
            .configstrings
            .get(&num)
            .map(|cs| cs.as_ptr())
            .unwrap_or_else(|| borrow.empty_cstr.as_ptr())
    })
}
unsafe extern "C" fn tramp_error(fmt: *const c_char) {
    let text = unsafe { cstr_to_string(fmt) };
    NATIVE_Q2_STATE.with(|s| s.borrow_mut().logs.push(format!("ERROR: {text}")));
}
unsafe extern "C" fn tramp_com_print(msg: *const c_char) {
    let text = unsafe { cstr_to_string(msg) };
    NATIVE_Q2_STATE.with(|s| s.borrow_mut().logs.push(text));
}
unsafe extern "C" fn tramp_broadcast_print(_level: c_int, msg: *const c_char) {
    let text = unsafe { cstr_to_string(msg) };
    NATIVE_Q2_STATE.with(|s| s.borrow_mut().logs.push(text));
}
unsafe extern "C" fn tramp_client_print(_ent: *mut c_void, _level: c_int, msg: *const c_char) {
    let text = unsafe { cstr_to_string(msg) };
    NATIVE_Q2_STATE.with(|s| s.borrow_mut().logs.push(text));
}
unsafe extern "C" fn tramp_center_print(_ent: *mut c_void, msg: *const c_char) {
    let text = unsafe { cstr_to_string(msg) };
    NATIVE_Q2_STATE.with(|s| s.borrow_mut().logs.push(text));
}
unsafe extern "C" fn tramp_modelindex(name: *const c_char) -> c_int {
    let n = unsafe { cstr_to_string(name) };
    NATIVE_Q2_STATE.with(|s| NativeQ2TrampolineState::intern_index(&mut s.borrow_mut().models, &n))
}
unsafe extern "C" fn tramp_soundindex(name: *const c_char) -> c_int {
    let n = unsafe { cstr_to_string(name) };
    NATIVE_Q2_STATE.with(|s| NativeQ2TrampolineState::intern_index(&mut s.borrow_mut().sounds, &n))
}
unsafe extern "C" fn tramp_imageindex(name: *const c_char) -> c_int {
    let n = unsafe { cstr_to_string(name) };
    NATIVE_Q2_STATE.with(|s| NativeQ2TrampolineState::intern_index(&mut s.borrow_mut().images, &n))
}
unsafe extern "C" fn tramp_setmodel(_ent: *mut c_void, _name: *const c_char) {}
unsafe extern "C" fn tramp_trace(
    _start: *const f32,
    _mins: *const f32,
    _maxs: *const f32,
    end: *const f32,
    _passent: *mut c_void,
    _contentmask: c_int,
) -> ClassicTraceC {
    let mut tr = ClassicTraceC::default();
    if !end.is_null() {
        // SAFETY: `end` points to a valid `vec3_t` (3 floats).
        tr.endpos = unsafe { [*end, *end.add(1), *end.add(2)] };
    }
    tr
}
fn unobstructed_rerelease_trace(end: *const f32) -> RereleaseTraceC {
    let mut tr = RereleaseTraceC::default();
    if !end.is_null() {
        // SAFETY: `end` points to a valid `vec3_t` (3 floats).
        tr.endpos = unsafe { [*end, *end.add(1), *end.add(2)] };
    }
    tr
}
unsafe extern "C" fn tramp_trace_rerelease(
    _start: *const f32,
    _mins: *const f32,
    _maxs: *const f32,
    end: *const f32,
    _passent: *const c_void,
    _contentmask: c_int,
) -> RereleaseTraceC {
    unobstructed_rerelease_trace(end)
}
unsafe extern "C" fn tramp_clip_rerelease(
    _entity: *mut c_void,
    _start: *const f32,
    _mins: *const f32,
    _maxs: *const f32,
    end: *const f32,
    _contentmask: c_int,
) -> RereleaseTraceC {
    unobstructed_rerelease_trace(end)
}
unsafe extern "C" fn tramp_pointcontents(_point: *const f32) -> c_int {
    0
}
unsafe extern "C" fn tramp_in_pvs(_p1: *const f32, _p2: *const f32) -> c_int {
    1
}
unsafe extern "C" fn tramp_in_pvs_bool(_p1: *const f32, _p2: *const f32, _portals: bool) -> bool {
    true
}
unsafe extern "C" fn tramp_set_area_portal(_portal: c_int, _open: c_int) {}
unsafe extern "C" fn tramp_set_area_portal_bool(_portal: c_int, _open: bool) {}
unsafe extern "C" fn tramp_areas_connected(_a1: c_int, _a2: c_int) -> c_int {
    1
}
unsafe extern "C" fn tramp_areas_connected_bool(_a1: c_int, _a2: c_int) -> bool {
    true
}
unsafe extern "C" fn tramp_linkentity(_ent: *mut c_void) {}
unsafe extern "C" fn tramp_unlinkentity(_ent: *mut c_void) {}
unsafe extern "C" fn tramp_box_edicts(
    _: *const f32,
    _: *const f32,
    _: *mut *mut c_void,
    _: c_int,
    _: c_int,
) -> c_int {
    0
}
unsafe extern "C" fn tramp_box_edicts_rerelease(
    _: *const f32,
    _: *const f32,
    _: *mut *mut c_void,
    _: usize,
    _: c_int,
    _: *const c_void,
    _: *mut c_void,
) -> usize {
    0
}
unsafe extern "C" fn tramp_pmove(_pm: *mut c_void) {}
unsafe extern "C" fn tramp_multicast(_origin: *const f32, _to: c_int) {}
unsafe extern "C" fn tramp_multicast_rerelease(_origin: *const f32, _to: c_int, _rel: bool) {}
unsafe extern "C" fn tramp_unicast(_ent: *mut c_void, _rel: c_int) {}
unsafe extern "C" fn tramp_unicast_rerelease(_ent: *mut c_void, _rel: bool, _dupe: u32) {}
unsafe extern "C" fn tramp_write_int(_v: c_int) {}
unsafe extern "C" fn tramp_write_float(_v: f32) {}
unsafe extern "C" fn tramp_write_str(_s: *const c_char) {}
unsafe extern "C" fn tramp_write_vec(_v: *const f32) {}
unsafe extern "C" fn tramp_write_entity(_e: *const c_void) {}
unsafe extern "C" fn tramp_tag_malloc_i32(size: c_int, tag: c_int) -> *mut c_void {
    NATIVE_Q2_STATE.with(|s| s.borrow_mut().tag_malloc(size.max(0) as usize, tag))
}
unsafe extern "C" fn tramp_tag_malloc_usize(size: usize, tag: c_int) -> *mut c_void {
    NATIVE_Q2_STATE.with(|s| s.borrow_mut().tag_malloc(size, tag))
}
unsafe extern "C" fn tramp_tag_free(block: *mut c_void) {
    NATIVE_Q2_STATE.with(|s| s.borrow_mut().tag_free(block));
}
unsafe extern "C" fn tramp_free_tags(tag: c_int) {
    NATIVE_Q2_STATE.with(|s| s.borrow_mut().free_tags(tag));
}
unsafe extern "C" fn tramp_cvar(
    name: *const c_char,
    value: *const c_char,
    flags: c_int,
) -> *mut ClassicCvarC {
    let n = unsafe { cstr_to_string(name) };
    let v = (!value.is_null()).then(|| unsafe { cstr_to_string(value) });
    NATIVE_Q2_STATE.with(|s| s.borrow_mut().cvar_get(&n, v.as_deref(), flags))
}
unsafe extern "C" fn tramp_cvar_set(
    name: *const c_char,
    value: *const c_char,
) -> *mut ClassicCvarC {
    let n = unsafe { cstr_to_string(name) };
    let v = unsafe { cstr_to_string(value) };
    NATIVE_Q2_STATE.with(|s| s.borrow_mut().cvar_set(&n, &v))
}
unsafe extern "C" fn tramp_cvar_rerelease(
    name: *const c_char,
    value: *const c_char,
    flags: u32,
) -> *mut RereleaseCvarC {
    let n = unsafe { cstr_to_string(name) };
    let v = (!value.is_null()).then(|| unsafe { cstr_to_string(value) });
    NATIVE_Q2_STATE.with(|s| s.borrow_mut().rerelease_cvar_get(&n, v.as_deref(), flags))
}
unsafe extern "C" fn tramp_cvar_set_rerelease(
    name: *const c_char,
    value: *const c_char,
) -> *mut RereleaseCvarC {
    let n = unsafe { cstr_to_string(name) };
    let v = unsafe { cstr_to_string(value) };
    NATIVE_Q2_STATE.with(|s| s.borrow_mut().rerelease_cvar_set(&n, &v))
}
unsafe extern "C" fn tramp_argc() -> c_int {
    0
}
unsafe extern "C" fn tramp_argv(_n: c_int) -> *const c_char {
    NATIVE_Q2_STATE.with(|s| s.borrow().empty_cstr.as_ptr())
}
unsafe extern "C" fn tramp_args() -> *const c_char {
    NATIVE_Q2_STATE.with(|s| s.borrow().empty_cstr.as_ptr())
}
unsafe extern "C" fn tramp_add_command_string(text: *const c_char) {
    let cmd = unsafe { cstr_to_string(text) };
    NATIVE_Q2_STATE.with(|s| s.borrow_mut().commands.push(cmd));
}
unsafe extern "C" fn tramp_debug_graph(_value: f32, _color: c_int) {}
unsafe extern "C" fn tramp_get_extension(_name: *const c_char) -> *mut c_void {
    std::ptr::null_mut()
}
unsafe extern "C" fn tramp_bot_edict(_: *const c_void) {}
unsafe extern "C" fn tramp_bot_move(_: *const c_void, _: *const f32, _: f32) -> c_int {
    0
}
unsafe extern "C" fn tramp_bot_follow(_: *const c_void, _: *const c_void) -> c_int {
    0
}
unsafe extern "C" fn tramp_get_path(_: *const c_void, _: *mut c_void) -> bool {
    false
}
unsafe extern "C" fn tramp_loc_print(
    _: *mut c_void,
    _: c_int,
    _: *const c_char,
    _: *const *const c_char,
    _: usize,
) {
}
unsafe extern "C" fn tramp_draw_5_pp(_: *const f32, _: *const f32, _: *const u32, _: f32, _: bool) {
}
unsafe extern "C" fn tramp_draw_5_pf(_: *const f32, _: f32, _: *const u32, _: f32, _: bool) {}
unsafe extern "C" fn tramp_draw_6_txt(
    _: *const f32,
    _: *const c_char,
    _: *const u32,
    _: f32,
    _: f32,
    _: bool,
) {
}
unsafe extern "C" fn tramp_draw_7_txt(
    _: *const f32,
    _: *const f32,
    _: *const c_char,
    _: *const u32,
    _: f32,
    _: f32,
    _: bool,
) {
}
unsafe extern "C" fn tramp_draw_cyl(_: *const f32, _: f32, _: f32, _: *const u32, _: f32, _: bool) {
}
unsafe extern "C" fn tramp_draw_ray(
    _: *const f32,
    _: *const f32,
    _: f32,
    _: f32,
    _: *const u32,
    _: f32,
    _: bool,
) {
}
unsafe extern "C" fn tramp_draw_arrow(
    _: *const f32,
    _: *const f32,
    _: f32,
    _: *const u32,
    _: *const u32,
    _: f32,
    _: bool,
) {
}
unsafe extern "C" fn tramp_report_match(_: bool) {}
unsafe extern "C" fn tramp_server_frame() -> u32 {
    NATIVE_Q2_STATE.with(|s| s.borrow().server_frame)
}
unsafe extern "C" fn tramp_clipboard(_: *const c_char) {}
unsafe extern "C" fn tramp_info_val(
    _: *const c_char,
    _: *const c_char,
    buf: *mut c_char,
    len: usize,
) -> usize {
    if !buf.is_null() && len > 0 {
        // SAFETY: caller supplied a writable buffer of at least 1 byte.
        unsafe { *buf = 0 };
    }
    0
}
unsafe extern "C" fn tramp_info_remove(_: *mut c_char, _: *const c_char) -> bool {
    false
}
unsafe extern "C" fn tramp_info_set(_: *mut c_char, _: *const c_char, _: *const c_char) -> bool {
    false
}

/// Build a fully populated LP64 Classic Q2 `game_import_t` (zero NULL pointers).
pub fn classic_game_import_table() -> ClassicGameImportC {
    // SAFETY: On System V LP64 / Win64, fixed pointer/integer arguments precede
    // variadic arguments in identical calling registers; our logging trampolines
    // only read the fixed `fmt` string and never access varargs.
    let bprintf: unsafe extern "C" fn(c_int, *const c_char, ...) =
        unsafe { std::mem::transmute(tramp_bprintf as unsafe extern "C" fn(c_int, *const c_char)) };
    let dprintf: unsafe extern "C" fn(*const c_char, ...) =
        unsafe { std::mem::transmute(tramp_dprintf as unsafe extern "C" fn(*const c_char)) };
    let cprintf: unsafe extern "C" fn(*mut c_void, c_int, *const c_char, ...) = unsafe {
        std::mem::transmute(
            tramp_cprintf as unsafe extern "C" fn(*mut c_void, c_int, *const c_char),
        )
    };
    let centerprintf: unsafe extern "C" fn(*mut c_void, *const c_char, ...) = unsafe {
        std::mem::transmute(tramp_centerprintf as unsafe extern "C" fn(*mut c_void, *const c_char))
    };
    let error: unsafe extern "C" fn(*const c_char, ...) =
        unsafe { std::mem::transmute(tramp_error as unsafe extern "C" fn(*const c_char)) };
    ClassicGameImportC {
        bprintf: Some(bprintf),
        dprintf: Some(dprintf),
        cprintf: Some(cprintf),
        centerprintf: Some(centerprintf),
        sound: Some(tramp_sound),
        positioned_sound: Some(tramp_positioned_sound),
        configstring: Some(tramp_configstring),
        error: Some(error),
        modelindex: Some(tramp_modelindex),
        soundindex: Some(tramp_soundindex),
        imageindex: Some(tramp_imageindex),
        setmodel: Some(tramp_setmodel),
        trace: Some(tramp_trace),
        pointcontents: Some(tramp_pointcontents),
        in_pvs: Some(tramp_in_pvs),
        in_phs: Some(tramp_in_pvs),
        set_area_portal_state: Some(tramp_set_area_portal),
        areas_connected: Some(tramp_areas_connected),
        linkentity: Some(tramp_linkentity),
        unlinkentity: Some(tramp_unlinkentity),
        box_edicts: Some(tramp_box_edicts),
        pmove: Some(tramp_pmove),
        multicast: Some(tramp_multicast),
        unicast: Some(tramp_unicast),
        write_char: Some(tramp_write_int),
        write_byte: Some(tramp_write_int),
        write_short: Some(tramp_write_int),
        write_long: Some(tramp_write_int),
        write_float: Some(tramp_write_float),
        write_string: Some(tramp_write_str),
        write_position: Some(tramp_write_vec),
        write_dir: Some(tramp_write_vec),
        write_angle: Some(tramp_write_float),
        tag_malloc: Some(tramp_tag_malloc_i32),
        tag_free: Some(tramp_tag_free),
        free_tags: Some(tramp_free_tags),
        cvar: Some(tramp_cvar),
        cvar_set: Some(tramp_cvar_set),
        cvar_forceset: Some(tramp_cvar_set),
        argc: Some(tramp_argc),
        argv: Some(tramp_argv),
        args: Some(tramp_args),
        add_command_string: Some(tramp_add_command_string),
        debug_graph: Some(tramp_debug_graph),
    }
}

/// Build a fully populated LP64 Q2 Rerelease (API 2023) `game_import_t` (zero NULL pointers).
pub fn rerelease_game_import_table() -> RereleaseGameImportC {
    RereleaseGameImportC {
        tick_rate: 40,
        frame_time_s: 0.025,
        frame_time_ms: 25,
        broadcast_print: Some(tramp_broadcast_print),
        com_print: Some(tramp_com_print),
        client_print: Some(tramp_client_print),
        center_print: Some(tramp_center_print),
        sound: Some(tramp_sound_rerelease),
        positioned_sound: Some(tramp_positioned_sound_rerelease),
        local_sound: Some(tramp_local_sound),
        configstring: Some(tramp_configstring),
        get_configstring: Some(tramp_get_configstring),
        com_error: Some(tramp_com_print),
        modelindex: Some(tramp_modelindex),
        soundindex: Some(tramp_soundindex),
        imageindex: Some(tramp_imageindex),
        setmodel: Some(tramp_setmodel),
        trace: Some(tramp_trace_rerelease),
        clip: Some(tramp_clip_rerelease),
        pointcontents: Some(tramp_pointcontents),
        in_pvs: Some(tramp_in_pvs_bool),
        in_phs: Some(tramp_in_pvs_bool),
        set_area_portal_state: Some(tramp_set_area_portal_bool),
        areas_connected: Some(tramp_areas_connected_bool),
        linkentity: Some(tramp_linkentity),
        unlinkentity: Some(tramp_unlinkentity),
        box_edicts: Some(tramp_box_edicts_rerelease),
        multicast: Some(tramp_multicast_rerelease),
        unicast: Some(tramp_unicast_rerelease),
        write_char: Some(tramp_write_int),
        write_byte: Some(tramp_write_int),
        write_short: Some(tramp_write_int),
        write_long: Some(tramp_write_int),
        write_float: Some(tramp_write_float),
        write_string: Some(tramp_write_str),
        write_position: Some(tramp_write_vec),
        write_dir: Some(tramp_write_vec),
        write_angle: Some(tramp_write_float),
        write_entity: Some(tramp_write_entity),
        tag_malloc: Some(tramp_tag_malloc_usize),
        tag_free: Some(tramp_tag_free),
        free_tags: Some(tramp_free_tags),
        cvar: Some(tramp_cvar_rerelease),
        cvar_set: Some(tramp_cvar_set_rerelease),
        cvar_forceset: Some(tramp_cvar_set_rerelease),
        argc: Some(tramp_argc),
        argv: Some(tramp_argv),
        args: Some(tramp_args),
        add_command_string: Some(tramp_add_command_string),
        debug_graph: Some(tramp_debug_graph),
        get_extension: Some(tramp_get_extension),
        bot_register_edict: Some(tramp_bot_edict),
        bot_unregister_edict: Some(tramp_bot_edict),
        bot_move_to_point: Some(tramp_bot_move),
        bot_follow_actor: Some(tramp_bot_follow),
        get_path_to_goal: Some(tramp_get_path),
        loc_print: Some(tramp_loc_print),
        draw_line: Some(tramp_draw_5_pp),
        draw_point: Some(tramp_draw_5_pf),
        draw_circle: Some(tramp_draw_5_pf),
        draw_bounds: Some(tramp_draw_5_pp),
        draw_sphere: Some(tramp_draw_5_pf),
        draw_oriented_world_text: Some(tramp_draw_6_txt),
        draw_static_world_text: Some(tramp_draw_7_txt),
        draw_cylinder: Some(tramp_draw_cyl),
        draw_ray: Some(tramp_draw_ray),
        draw_arrow: Some(tramp_draw_arrow),
        report_match_details_multicast: Some(tramp_report_match),
        server_frame: Some(tramp_server_frame),
        send_to_clipboard: Some(tramp_clipboard),
        info_value_for_key: Some(tramp_info_val),
        info_remove_key: Some(tramp_info_remove),
        info_set_value_for_key: Some(tramp_info_set),
    }
}

/// Reset thread-local trampoline state (useful between independent test sessions).
pub fn reset_native_q2_trampoline_state() {
    NATIVE_Q2_STATE.with(|s| *s.borrow_mut() = NativeQ2TrampolineState::default());
}

/// Dynamically loaded native Linux/Unix Quake III Arena `.so` module
/// exposing `dllEntry` and `vmMain`.
pub struct NativeQ3Library {
    inner: NativeQ2Library,
    vm_main: *mut c_void,
}

impl std::fmt::Debug for NativeQ3Library {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeQ3Library")
            .field("path", &self.inner.path)
            .field("abi", &self.inner.abi)
            .finish()
    }
}

/// C signature of Q3 native `dllEntry(intptr_t (*syscallptr)(intptr_t arg, ...))`.
pub type Q3NativeSyscallFn = unsafe extern "C" fn(isize, ...) -> isize;

impl NativeQ3Library {
    /// Open a native Q3 `.so` module (`qagame*.so`, `cgame*.so`, `ui*.so`) and
    /// resolve both `dllEntry` and `vmMain`.
    pub fn open(path: &Path) -> Result<Self, String> {
        let inner = NativeQ2Library::open_with_symbol(path, "dllEntry")?;
        let vm_main = inner.lookup_symbol("vmMain")?;
        Ok(Self { inner, vm_main })
    }

    pub fn path(&self) -> &Path {
        self.inner.path()
    }

    pub fn abi(&self) -> ElfNativeAbiInfo {
        self.inner.abi()
    }

    /// Invoke `dllEntry(syscallptr)` on the loaded Q3 shared library.
    ///
    /// # Safety
    /// `syscall` must remain valid for the entire lifetime of the loaded module.
    pub unsafe fn call_dll_entry(&self, syscall: Q3NativeSyscallFn) {
        type DllEntryFn = unsafe extern "C" fn(Q3NativeSyscallFn);
        // SAFETY: `dllEntry` was resolved via `dlsym` from a host-matching ELF `.so`.
        unsafe {
            let func: DllEntryFn = std::mem::transmute(self.inner.get_game_api_ptr());
            func(syscall);
        }
    }

    /// Invoke `vmMain(command, arg0..arg11)` on the loaded Q3 shared library.
    ///
    /// # Safety
    /// `call_dll_entry` must have been called first with a valid syscall handler.
    pub unsafe fn call_vm_main(&self, command: i32, args: &[i32; 12]) -> i32 {
        type VmMainFn = unsafe extern "C" fn(
            c_int,
            c_int,
            c_int,
            c_int,
            c_int,
            c_int,
            c_int,
            c_int,
            c_int,
            c_int,
            c_int,
            c_int,
            c_int,
        ) -> c_int;
        // SAFETY: `vmMain` was resolved via `dlsym` from a host-matching ELF `.so`.
        unsafe {
            let func: VmMainFn = std::mem::transmute(self.vm_main);
            func(
                command, args[0], args[1], args[2], args[3], args[4], args[5], args[6], args[7],
                args[8], args[9], args[10], args[11],
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn make_elf_header(class: u8, endian: u8, elf_type: u16, machine: u16) -> Vec<u8> {
        let mut buf = vec![0u8; 64];
        buf[0..4].copy_from_slice(&ELF_MAGIC);
        buf[4] = class;
        buf[5] = endian;
        buf[6] = 1; // EV_CURRENT
        let put_u16 = |b: &mut [u8], off: usize, v: u16| {
            let bytes = if endian == ELFDATA2LSB {
                v.to_le_bytes()
            } else {
                v.to_be_bytes()
            };
            b[off] = bytes[0];
            b[off + 1] = bytes[1];
        };
        put_u16(&mut buf, 16, elf_type);
        put_u16(&mut buf, 18, machine);
        buf
    }

    fn write_temp_file(name: &str, bytes: &[u8]) -> PathBuf {
        let mut path = std::env::temp_dir();
        let pid = std::process::id();
        path.push(format!("quake_guest_native_so_{pid}_{name}"));
        let mut f = std::fs::File::create(&path).expect("create temp file");
        f.write_all(bytes).expect("write temp file");
        path
    }

    #[test]
    fn rejects_windows_pe_dll_cleanly() {
        let mut pe = vec![0u8; 64];
        pe[0] = b'M';
        pe[1] = b'Z';
        let err = validate_native_elf_bytes(&pe).unwrap_err();
        assert!(err.contains("Windows PE/DLL"), "unexpected error: {err}");

        let path = write_temp_file("gamex86.dll", &pe);
        let open_err = NativeQ2Library::open(&path).unwrap_err();
        let _ = std::fs::remove_file(&path);
        assert!(
            open_err.contains("Windows PE/DLL"),
            "unexpected open error: {open_err}"
        );
    }

    #[test]
    fn rejects_i386_or_mismatched_arch_elf_cleanly() {
        let host = host_elf_abi();
        // Pick an architecture guaranteed different from the host.
        let wrong_header = if host.machine == EM_X86_64 {
            make_elf_header(ELFCLASS32, ELFDATA2LSB, ET_DYN, EM_386)
        } else {
            make_elf_header(ELFCLASS64, ELFDATA2LSB, ET_DYN, EM_X86_64)
        };
        let err = validate_native_elf_bytes(&wrong_header).unwrap_err();
        assert!(err.contains("ELF ABI mismatch"), "unexpected error: {err}");

        let path = write_temp_file("gamei386.so", &wrong_header);
        let open_err = NativeQ2Library::open(&path).unwrap_err();
        let _ = std::fs::remove_file(&path);
        assert!(
            open_err.contains("ELF ABI mismatch"),
            "unexpected open error: {open_err}"
        );
    }

    #[test]
    fn rejects_invalid_truncated_and_non_shared_elf() {
        assert!(validate_native_elf_bytes(&[0u8; 8])
            .unwrap_err()
            .contains("too small"));
        assert!(validate_native_elf_bytes(&[
            0xde, 0xad, 0xbe, 0xef, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        ])
        .unwrap_err()
        .contains("not a valid ELF"));

        let host = host_elf_abi();
        let exec_elf = make_elf_header(
            host.elf_class,
            host.endianness,
            2, /* ET_EXEC */
            host.machine,
        );
        assert!(validate_native_elf_bytes(&exec_elf)
            .unwrap_err()
            .contains("not a shared library"));

        let wrong_endian = if host.endianness == ELFDATA2LSB {
            ELFDATA2MSB
        } else {
            ELFDATA2LSB
        };
        let bad_endian = make_elf_header(host.elf_class, wrong_endian, ET_DYN, host.machine);
        assert!(validate_native_elf_bytes(&bad_endian)
            .unwrap_err()
            .contains("endianness mismatch"));
    }

    #[test]
    fn accepts_host_matching_elf_header_and_rejects_missing_file() {
        let host = host_elf_abi();
        let ok_hdr = make_elf_header(host.elf_class, host.endianness, ET_DYN, host.machine);
        let parsed = validate_native_elf_bytes(&ok_hdr).expect("host ELF header valid");
        assert_eq!(parsed, host);

        let err = NativeQ2Library::open(Path::new("/nonexistent/path/game_does_not_exist.so"))
            .unwrap_err();
        assert!(err.contains("failed to open"), "unexpected error: {err}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn missing_get_game_api_symbol_fails_cleanly_on_real_native_so() {
        // Locate a real host-matching shared library on Linux (e.g. libm or libc)
        // to exercise real dlopen + dlsym failure + dlclose cleanup.
        let candidates = [
            "/lib/x86_64-linux-gnu/libm.so.6",
            "/usr/lib/x86_64-linux-gnu/libm.so.6",
            "/usr/lib/libm.so.6",
            "/lib64/libm.so.6",
            "/usr/lib64/libm.so.6",
            "/lib/aarch64-linux-gnu/libm.so.6",
        ];
        if let Some(lib_path) = candidates.iter().map(Path::new).find(|p| p.exists()) {
            // GetGameAPI does not exist in libm.so.6 — must fail cleanly on symbol lookup.
            let err = NativeQ2Library::open(lib_path).unwrap_err();
            assert!(
                err.contains("symbol 'GetGameAPI' not found"),
                "unexpected symbol error: {err}"
            );

            // And opening a known symbol (e.g. `cos`) succeeds and drops cleanly.
            let loaded = NativeQ2Library::open_with_symbol(lib_path, "cos")
                .expect("open libm with cos symbol");
            assert!(!loaded.get_game_api_ptr().is_null());
            assert!(loaded.lookup_symbol("sin").is_ok());
            assert!(loaded
                .lookup_symbol("definitely_nonexistent_quake_symbol_xyz")
                .is_err());
            drop(loaded);
        }
    }
}
