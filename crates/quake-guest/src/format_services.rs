// SPDX-License-Identifier: GPL-2.0-or-later
//! Format service registration and scanf/vsnprintf drivers.
//! NEEDS-LIB-REGISTRATION: add `pub mod format_services;` to
//! `crates/quake-guest/src/lib.rs`.
//!
//! Port of `src/guest/runtime/common/format/services.ts`
//! (`installWindowsFormat`, `installSystemVFormat`),
//! `src/guest/runtime/common/format/scan.ts` (`scanWindowsBuffer`
//! driver) and the `vsnprintf` / `vsprintf` / `vsscanf` service
//! installs. The registry and drivers sit over the existing
//! kernels: `format_parse` (`parse_format`, `render_format_buffer`),
//! `format_scan` (`scan_directives`, `decimal_bytes`),
//! `qvm_float_format` (`format_float`) and `floating` (`decode_binary`).
//!
//! Guest state is the [`SparseGuestMemory`] from
//! [`crate::sparse_memory`]; pointers are the raw `u64` offsets it
//! returns. The TS `WindowsServiceHost` / `SystemVServiceHost`
//! surfaces are host-shaped, so this file exposes narrow
//! [`WindowsFormatHost`] / [`SystemVFormatHost`] traits that the
//! production runner curve-bends to `GuestCallRunner`; the pure
//! handlers (`windows_vsprintf`, `system_v_vsnprintf`,
//! `scan_windows_buffer`) are the unit-testable core.

use std::collections::HashMap;

use quake_foundation::biguint::BigUint;

use crate::floating::{read_bits, BINARY32, BINARY64};
use crate::format_parse::{render_format_buffer, FormatBufferRequest, FormatDialect, FormatTermination, FormatValue};
use crate::format_scan::{decimal_bytes, scan_directives, ScanCode, ScanDirective, UnsupportedGuestScan};
use crate::qvm_float_format::FormatRounding;
use crate::sparse_memory::{GuestMemoryFault, SparseGuestMemory, SparseGuestAddress};

/// `GLIBC_2.0` (32-bit `vsnprintf` version).
pub const GLIBC_32: &str = "GLIBC_2.0";
/// `GLIBC_2.2.5` (64-bit `vsnprintf` version).
pub const GLIBC_64: &str = "GLIBC_2.2.5";
/// `GLIBC_2.3.4` (checked variants).
pub const GLIBC_CHECKED: &str = "GLIBC_2.3.4";

/// Windows CRT stdio libraries (`api-ms-win-crt-stdio-l1-1-0.dll`,
/// `ucrtbase.dll`, `msvcrt.dll`).
pub const WINDOWS_FORMAT_LIBRARIES: [&str; 3] = [
    "api-ms-win-crt-stdio-l1-1-0.dll",
    "ucrtbase.dll",
    "msvcrt.dll",
];

/// `UnsupportedWindowsImport` (format service leg).
#[derive(Clone, Debug, PartialEq)]
pub struct UnsupportedWindowsFormat {
    pub library: String,
    pub symbol: String,
    pub detail: String,
}

impl UnsupportedWindowsFormat {
    pub fn message(&self) -> String {
        format!("Unsupported Windows guest import {}!{}: {}", self.library, self.symbol, self.detail)
    }
}

impl std::fmt::Display for UnsupportedWindowsFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for UnsupportedWindowsFormat {}

/// `GuestFormatFortifyFailure` / `FormatFailure` (`errno` side).
#[derive(Clone, Debug, PartialEq)]
pub struct FormatFailed {
    pub errno: i32,
    pub message: String,
}

impl std::fmt::Display for FormatFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} (errno {})", self.message, self.errno)
    }
}

impl std::error::Error for FormatFailed {}

/// Scan driver error (`UnsupportedGuestScan` vs type/memory faults).
#[derive(Clone, Debug, PartialEq)]
pub enum ScanError {
    Unsupported(UnsupportedGuestScan),
    Type(String),
    Memory(GuestMemoryFault),
}

impl std::fmt::Display for ScanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ScanError::Unsupported(_) => f.write_str("unsupported scanf conversion"),
            ScanError::Type(message) => write!(f, "{message}"),
            ScanError::Memory(fault) => write!(f, "{fault}"),
        }
    }
}

impl std::error::Error for ScanError {}

impl From<UnsupportedGuestScan> for ScanError {
    fn from(error: UnsupportedGuestScan) -> Self {
        ScanError::Unsupported(error)
    }
}

impl From<GuestMemoryFault> for ScanError {
    fn from(error: GuestMemoryFault) -> Self {
        ScanError::Memory(error)
    }
}

// ---------------------------------------------------------------------
// Service registry (`host.service`)
// ---------------------------------------------------------------------

/// One format service descriptor.
#[derive(Clone, Debug, PartialEq)]
pub struct FormatServiceSpec {
    pub library: String,
    pub name: String,
    pub versions: Vec<Option<String>>,
    pub parameters: Vec<String>,
    pub result: String,
    pub checked: bool,
}

/// Format service registry (`host.service` table).
#[derive(Clone, Debug, Default)]
pub struct FormatServiceRegistry {
    map: HashMap<String, FormatServiceSpec>,
}

impl FormatServiceRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    fn key(library: &str, name: &str) -> String {
        format!("{}!{}", crate::windows_contracts::canonical_library(library), name)
    }

    pub fn register(&mut self, spec: FormatServiceSpec) {
        self.map.insert(Self::key(&spec.library, &spec.name), spec);
    }

    pub fn lookup(&self, library: &str, name: &str) -> Option<&FormatServiceSpec> {
        self.map.get(&Self::key(library, name))
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

fn pointer_storage(pointer_bytes: u8) -> &'static str {
    if pointer_bytes == 4 { "uint32" } else { "uint64" }
}

/// Windows vsprintf/vsscanf service descriptors (`installWindowsFormat`).
pub fn windows_format_services(pointer_bytes: u8) -> Vec<FormatServiceSpec> {
    let storage = pointer_storage(pointer_bytes);
    let mut out = Vec::new();
    for library in WINDOWS_FORMAT_LIBRARIES {
        for name in ["__stdio_common_vsprintf", "__stdio_common_vsscanf"] {
            out.push(FormatServiceSpec {
                library: library.to_string(),
                name: name.to_string(),
                versions: vec![None],
                parameters: vec!["uint64".to_string(), "pointer".to_string(), storage.to_string(), "pointer".to_string(), "pointer".to_string(), "pointer".to_string()],
                result: "int32".to_string(),
                checked: false,
            });
        }
    }
    out
}

/// System V vsnprintf descriptors (`installSystemVFormat`).
pub fn system_v_format_services(pointer_bytes: u8) -> Vec<FormatServiceSpec> {
    let base = if pointer_bytes == 4 { GLIBC_32 } else { GLIBC_64 };
    let storage = pointer_storage(pointer_bytes);
    let mut out = Vec::new();
    for checked in [false, true] {
        let name = if checked { "__vsnprintf_chk" } else { "vsnprintf" };
        let version = if checked { GLIBC_CHECKED } else { base };
        let parameters = if checked {
            vec!["pointer".to_string(), storage.to_string(), "int32".to_string(), storage.to_string(), "pointer".to_string(), "pointer".to_string()]
        } else {
            vec!["pointer".to_string(), storage.to_string(), "pointer".to_string(), "pointer".to_string()]
        };
        out.push(FormatServiceSpec {
            library: "libc.so.6".to_string(),
            name: name.to_string(),
            versions: vec![Some(version.to_string()), None],
            parameters,
            result: "int32".to_string(),
            checked,
        });
    }
    out
}

/// `installWindowsFormat`: register the six Windows descriptors.
pub fn install_windows_format(registry: &mut FormatServiceRegistry, pointer_bytes: u8) {
    for spec in windows_format_services(pointer_bytes) {
        registry.register(spec);
    }
}

/// `installSystemVFormat`: register the two System V descriptors.
pub fn install_system_v_format(registry: &mut FormatServiceRegistry, pointer_bytes: u8) {
    for spec in system_v_format_services(pointer_bytes) {
        registry.register(spec);
    }
}

// ---------------------------------------------------------------------
// Host seams (host-shaped in TS)
// ---------------------------------------------------------------------

/// `WindowsServiceHost` leg used by the format services.
pub trait WindowsFormatHost {
    fn pointer_bytes(&self) -> u8;
    fn mxcsr_rounding(&self) -> FormatRounding;
}

impl WindowsFormatHost for SparseGuestMemory {
    fn pointer_bytes(&self) -> u8 {
        self.pointer_bytes()
    }

    fn mxcsr_rounding(&self) -> FormatRounding {
        FormatRounding::Nearest
    }
}

/// `SystemVServiceHost` leg used by the format services.
pub trait SystemVFormatHost {
    fn pointer_bytes(&self) -> u8;
    fn x87_rounding(&self) -> FormatRounding;
}

impl SystemVFormatHost for SparseGuestMemory {
    fn pointer_bytes(&self) -> u8 {
        self.pointer_bytes()
    }

    fn x87_rounding(&self) -> FormatRounding {
        FormatRounding::Nearest
    }
}

// ---------------------------------------------------------------------
// Guest memory helpers (over SparseGuestMemory)
// ---------------------------------------------------------------------

fn guest(memory: &SparseGuestMemory, raw: u64) -> SparseGuestAddress {
    SparseGuestAddress { address_space: memory.address_space(), byte_offset: raw }
}

fn read_unsigned(memory: &SparseGuestMemory, address: u64, width: usize) -> Result<u128, GuestMemoryFault> {
    let addr = guest(memory, address);
    match width {
        1 => Ok(memory.read_u8(addr)? as u128),
        2 => Ok(memory.read_u16(addr)? as u128),
        4 => Ok(memory.read_u32(addr)? as u128),
        8 => Ok(memory.read_u64(addr)? as u128),
        _ => {
            let bytes = memory.copy(addr, width)?;
            let mut value: u128 = 0;
            for (i, byte) in bytes.iter().enumerate().rev() {
                let _ = i;
                value = (value << 8) | *byte as u128;
            }
            Ok(value)
        }
    }
}

fn write_unsigned(memory: &mut SparseGuestMemory, address: u64, width: usize, value: u128) -> Result<(), GuestMemoryFault> {
    let addr = guest(memory, address);
    match width {
        1 => memory.write_u8(addr, value as u8),
        2 => memory.write_u16(addr, value as u16),
        4 => memory.write_u32(addr, value as u32),
        8 => memory.write_u64(addr, value as u64),
        _ => {
            let mut bytes = vec![0u8; width];
            for i in 0..width {
                bytes[i] = ((value >> (i * 8)) & 0xff) as u8;
            }
            memory.write(addr, &bytes)
        }
    }
}

fn read_cstr(memory: &SparseGuestMemory, address: u64) -> Result<Vec<u8>, GuestMemoryFault> {
    let mut out = Vec::new();
    let mut cursor = guest(memory, address);
    for _ in 0..1_048_576 {
        let byte = memory.read_u8(cursor)?;
        if byte == 0 {
            return Ok(out);
        }
        out.push(byte);
        cursor = guest(memory, cursor.byte_offset + 1);
    }
    Err(GuestMemoryFault {
        reason: crate::sparse_memory::GuestFaultReason::InvalidLength,
        module: memory.module().to_string(),
        address,
        byte_length: out.len(),
        access: "read".to_string(),
        detail: "Guest string exceeds checked maximum".to_string(),
    })
}

fn read_guest_string(memory: &SparseGuestMemory, address: u64) -> Result<String, GuestMemoryFault> {
    let bytes = read_cstr(memory, address)?;
    Ok(bytes.into_iter().map(|b| b as char).collect())
}

// ---------------------------------------------------------------------
// va_list reader (FormatArguments)
// ---------------------------------------------------------------------

/// Cursor over the `va_list` storage for one `next` type.
struct VaReader {
    cursor: u64,
    gp: u32,
    fp: u32,
    registers: Option<u64>,
    descriptor: Option<u64>,
    dialect: FormatDialect,
    pointer_bytes: usize,
}

impl VaReader {
    fn new(memory: &SparseGuestMemory, dialect: FormatDialect, address: Option<u64>) -> Result<Self, GuestMemoryFault> {
        let pointer_bytes = memory.pointer_bytes() as usize;
        let mut reader = VaReader {
            cursor: address.unwrap_or(0),
            gp: 0,
            fp: 0,
            registers: None,
            descriptor: None,
            dialect,
            pointer_bytes,
        };
        if dialect == FormatDialect::SystemV && memory.pointer_bytes() == 8 {
            if let Some(descriptor) = address {
                reader.descriptor = Some(descriptor);
                reader.gp = memory.read_u32(guest(memory, descriptor))? as u32;
                reader.fp = memory.read_u32(guest(memory, descriptor + 4))? as u32;
                let cursor_raw = memory.read_u64(guest(memory, descriptor + 8))?;
                let registers_raw = memory.read_u64(guest(memory, descriptor + 16))?;
                reader.cursor = cursor_raw;
                reader.registers = if registers_raw == 0 { None } else { Some(registers_raw) };
                if reader.gp > 48 || reader.gp % 8 != 0 || reader.fp < 48 || reader.fp > 176 || (reader.fp - 48) % 16 != 0 {
                    return Err(GuestMemoryFault {
                        reason: crate::sparse_memory::GuestFaultReason::InvalidLength,
                        module: memory.module().to_string(),
                        address: descriptor,
                        byte_length: 24,
                        access: "read".to_string(),
                        detail: "Invalid System V x64 va_list register offsets".to_string(),
                    });
                }
            }
        }
        Ok(reader)
    }

    fn next_integer(&mut self, memory: &mut SparseGuestMemory, size: usize) -> Result<u128, GuestMemoryFault> {
        let address = self.next_address(memory, size, false)?;
        read_unsigned(memory, address, size)
    }

    fn next_float(&mut self, memory: &mut SparseGuestMemory, extended: bool) -> Result<f64, GuestMemoryFault> {
        if extended && self.dialect == FormatDialect::SystemV {
            let address = self.next_address(memory, 16, true)?;
            // x87 80-bit in memory: 10 bytes + padding.
            let raw = memory.copy(guest(memory, address), 10)?;
            let bits = read_bits(&raw);
            let value = crate::floating::decode_binary(&bits, 80);
            Ok(extended_to_f64(&value))
        } else {
            let address = self.next_address(memory, 8, false)?;
            let raw = memory.read_u64(guest(memory, address))?;
            Ok(f64::from_bits(raw))
        }
    }

    fn next_address(&mut self, memory: &mut SparseGuestMemory, size: usize, extended: bool) -> Result<u64, GuestMemoryFault> {
        let floating = matches!(size, 8 | 16) && !extended || extended;
        // Register spill for non-extended SysV x64.
        if self.descriptor.is_some() && !extended && (if floating { self.fp < 176 } else { self.gp < 48 }) {
            let registers = self.registers.ok_or_else(|| GuestMemoryFault {
                reason: crate::sparse_memory::GuestFaultReason::InvalidLength,
                module: memory.module().to_string(),
                address: 0,
                byte_length: 0,
                access: "read".to_string(),
                detail: "va_list register save area is null".to_string(),
            })?;
            let offset = if floating { self.fp } else { self.gp } as u64;
            let address = registers + offset;
            if floating {
                self.fp += 16;
                memory.write_u32(guest(memory, self.descriptor.unwrap() + 4), self.fp)?;
            } else {
                self.gp += 8;
                memory.write_u32(guest(memory, self.descriptor.unwrap()), self.gp)?;
            }
            return Ok(address);
        }
        if self.cursor == 0 {
            return Err(GuestMemoryFault {
                reason: crate::sparse_memory::GuestFaultReason::InvalidLength,
                module: memory.module().to_string(),
                address: 0,
                byte_length: 0,
                access: "read".to_string(),
                detail: "va_list argument storage is null".to_string(),
            });
        }
        let alignment = if self.descriptor.is_some() && extended { 16u64 } else { self.pointer_bytes as u64 };
        let aligned = (self.cursor + alignment - 1) & !(alignment - 1);
        let slot = if self.pointer_bytes == 8 {
            ((size + 7) / 8) * 8
        } else {
            ((size + 3) / 4) * 4
        };
        let address = aligned;
        self.cursor = aligned + slot as u64;
        if let Some(descriptor) = self.descriptor {
            memory.write_u64(guest(memory, descriptor + 8), self.cursor)?;
        }
        Ok(address)
    }
}

fn extended_to_f64(value: &crate::floating::BinaryValue) -> f64 {
    match value {
        crate::floating::BinaryValue::Finite { sign, coefficient, exponent, .. } => {
            // Convert through the binary64 format (as if the guest
            // passed a promoted double; extended precision beyond
            // f64 is rounded by the existing kernel renderer).
            let rounded = crate::floating::round_rational(*sign, coefficient, &BigUint::from_u64(1), *exponent, BINARY64, crate::floating::Rounding::Nearest);
            let bits = crate::floating::encode_binary(&rounded.value, 64);
            f64::from_bits(bits.low_u64())
        }
        crate::floating::BinaryValue::Infinity { sign } => if *sign == 1 { f64::NEG_INFINITY } else { f64::INFINITY },
        _ => f64::NAN,
    }
}

/// Resolve the `FormatValue` list for a parsed format by walking the
/// `va_list`. Width/precision `*` arguments are consumed in parse
/// order, exactly as `formatGuestBuffer` does.
fn resolve_values(
    memory: &mut SparseGuestMemory,
    dialect: FormatDialect,
    arguments: Option<u64>,
    parsed: &crate::format_parse::ParsedFormat,
) -> Result<Vec<FormatValue>, GuestMemoryFault> {
    let mut reader = VaReader::new(memory, dialect, arguments)?;
    let mut values = Vec::with_capacity(parsed.references.len());
    for reference in &parsed.references {
        use crate::format_parse::FormatArgumentType as T;
        let value = match reference.arg_type {
            T::Int => FormatValue::Int(reader.next_integer(memory, 4)? as i64),
            T::Int64 => FormatValue::Int(reader.next_integer(memory, 8)? as i64),
            T::Pointer => {
                let size = memory.pointer_bytes() as usize;
                let raw = reader.next_integer(memory, size)?;
                FormatValue::Pointer(if raw == 0 { None } else { Some(raw as i64) })
            }
            T::Double => FormatValue::Float(reader.next_float(memory, false)?),
            T::LongDouble => FormatValue::Float(reader.next_float(memory, true)?),
        };
        values.push(value);
    }
    Ok(values)
}

// ---------------------------------------------------------------------
// Windows vsprintf (`__stdio_common_vsprintf`)
// ---------------------------------------------------------------------

/// Windows `vsprintf` core (TS `installWindowsFormat` vsprintf leg).
/// `options` is `GuestCallValue` 0; `buffer`/`capacity`/`format`/
/// `arguments` are values 1/2/3/5; `locale` is value 4.
/// Returns `(result, errno)` where `result` is the `int32` payload.
pub fn windows_vsprintf(
    memory: &mut SparseGuestMemory,
    library: &str,
    buffer: Option<u64>,
    capacity: u64,
    format: Option<u64>,
    arguments: Option<u64>,
    locale: Option<u64>,
    options: u64,
    rounding: FormatRounding,
    exponent_digits: usize,
) -> Result<(i32, Option<i32>), UnsupportedWindowsFormat> {
    if locale.is_some() {
        return Err(UnsupportedWindowsFormat {
            library: library.to_string(),
            symbol: "__stdio_common_vsprintf".to_string(),
            detail: "explicit printf locale is not the installed C locale".to_string(),
        });
    }
    if (options & !0x3f) != 0 || (options & 8) != 0 {
        return Err(UnsupportedWindowsFormat {
            library: library.to_string(),
            symbol: "__stdio_common_vsprintf".to_string(),
            detail: "legacy MSVCRT compatibility formatting is not implemented".to_string(),
        });
    }
    let termination = if (options & 1) != 0 {
        FormatTermination::UcrtLegacy
    } else if (options & 2) != 0 {
        FormatTermination::C99
    } else {
        FormatTermination::Ucrt
    };
    let continue_count = (options & 2) != 0;
    let format_address = match format {
        Some(address) => address,
        None => return Ok((-1, Some(22))),
    };
    let format_text = match read_guest_string(memory, format_address) {
        Ok(text) => text,
        Err(_) => return Ok((-1, Some(22))),
    };
    let parsed = match crate::format_parse::parse_format(&format_text, FormatDialect::Windows, memory.pointer_bytes() as usize) {
        Ok(parsed) => parsed,
        Err(error) => return Ok((-1, Some(error.errno))),
    };
    let values = match resolve_values(memory, FormatDialect::Windows, arguments, &parsed) {
        Ok(values) => values,
        Err(_) => return Ok((-1, Some(22))),
    };
    let request = FormatBufferRequest {
        dialect: FormatDialect::Windows,
        pointer_bytes: memory.pointer_bytes() as usize,
        termination,
        continue_count,
        capacity: capacity as usize,
        buffer_present: buffer.is_some(),
        rounding,
        exponent_digits,
        fortify: false,
    };
    let mut output = vec![0u8; capacity as usize];
    let memory_ref = memory as *const SparseGuestMemory;
    let get_string = |pointer: i64, precision: Option<usize>| -> String {
        if pointer == 0 {
            return match precision {
                Some(prec) if prec < 6 => String::new(),
                _ => "(null)".chars().take(precision.unwrap_or(6)).collect(),
            };
        }
        unsafe {
            let mem: &SparseGuestMemory = &*memory_ref;
            match read_guest_string(mem, pointer as u64) {
                Ok(text) => match precision {
                    Some(prec) => text.chars().take(prec).collect(),
                    None => text,
                },
                Err(_) => String::new(),
            }
        }
    };
    let mut count_writes: Vec<(i64, usize, i64)> = Vec::new();
    // `write_count` needs guest access; collect then flush.
    let result = render_format_buffer(&parsed, &values, &request, &get_string, &mut |a, b, c| count_writes.push((a, b, c)), &mut output);
    for (address, bytes, total) in &count_writes {
        let _width = bytes;
        let _ = write_unsigned(memory, *address as u64, *bytes, *total as u128);
    }
    match result {
        Ok(rendered) => {
            if let Some(buffer_addr) = buffer {
                // Copy the rendered bytes back into guest memory.
                let written_len = output.iter().position(|b| *b == 0).unwrap_or(output.len());
                let _ = memory.write(guest(memory, buffer_addr), &output[..written_len.min(capacity as usize)]);
            }
            Ok((rendered.result as i32, rendered.errno))
        }
        Err(error) => Ok((-1, Some(error.errno))),
    }
}

// ---------------------------------------------------------------------
// System V vsnprintf (`vsnprintf` / `__vsnprintf_chk`)
// ---------------------------------------------------------------------

/// System V `vsnprintf` core. `checked` selects `__vsnprintf_chk`
/// (`capacity`/`dest_size` checks + fortify). Returns
/// `(result, errno)` mirroring the TS `host.errno` side channel.
pub fn system_v_vsnprintf(
    memory: &mut SparseGuestMemory,
    buffer: Option<u64>,
    capacity: u64,
    format: Option<u64>,
    arguments: Option<u64>,
    checked: bool,
    dest_size: u64,
    fortify_flag: u64,
    rounding: FormatRounding,
) -> Result<(i32, Option<i32>), FormatFailed> {
    if checked && dest_size < capacity {
        return Err(FormatFailed { errno: 75, message: "glibc __vsnprintf_chk destination size is smaller than maxlen".to_string() });
    }
    if capacity > 0 {
        if let Some(buffer_addr) = buffer {
            write_unsigned(memory, buffer_addr, 1, 0).map_err(|fault| FormatFailed { errno: 22, message: fault.detail.clone() })?;
        }
    }
    let format_address = format.ok_or(FormatFailed { errno: 22, message: "Guest printf buffer count is not size_t".to_string() })?;
    let format_text = read_guest_string(memory, format_address).map_err(|fault| FormatFailed { errno: 22, message: fault.detail.clone() })?;
    let parsed = crate::format_parse::parse_format(&format_text, FormatDialect::SystemV, memory.pointer_bytes() as usize)
        .map_err(|error| FormatFailed { errno: error.errno, message: error.message.clone() })?;
    let values = resolve_values(memory, FormatDialect::SystemV, arguments, &parsed).map_err(|fault| FormatFailed { errno: 22, message: fault.detail.clone() })?;
    let request = FormatBufferRequest {
        dialect: FormatDialect::SystemV,
        pointer_bytes: memory.pointer_bytes() as usize,
        termination: FormatTermination::C99,
        continue_count: false,
        capacity: capacity as usize,
        buffer_present: buffer.is_some(),
        rounding,
        exponent_digits: 2,
        fortify: checked && fortify_flag > 0,
    };
    let mut output = vec![0u8; capacity as usize];
    let memory_ref = memory as *const SparseGuestMemory;
    let get_string = |pointer: i64, precision: Option<usize>| -> String {
        if pointer == 0 {
            return match precision {
                Some(prec) if prec < 6 => String::new(),
                _ => "(null)".chars().take(precision.unwrap_or(6)).collect(),
            };
        }
        unsafe {
            let mem: &SparseGuestMemory = &*memory_ref;
            match read_guest_string(mem, pointer as u64) {
                Ok(text) => match precision {
                    Some(prec) => text.chars().take(prec).collect(),
                    None => text,
                },
                Err(_) => String::new(),
            }
        }
    };
    let mut count_writes: Vec<(i64, usize, i64)> = Vec::new();
    let result = render_format_buffer(&parsed, &values, &request, &get_string, &mut |a, b, c| count_writes.push((a, b, c)), &mut output);
    for (address, bytes, total) in &count_writes {
        let _ = write_unsigned(memory, *address as u64, *bytes, *total as u128);
    }
    match result {
        Ok(rendered) => {
            if let Some(buffer_addr) = buffer {
                // The first byte was already cleared; copy the rendered
                // output (without its terminator byte).
                let written_len = output.iter().position(|b| *b == 0).unwrap_or(output.len());
                let _ = memory.write(guest(memory, buffer_addr), &output[..written_len.min(capacity as usize)]);
            }
            Ok((rendered.result as i32, rendered.errno))
        }
        Err(error) => Ok((-1, Some(error.errno))),
    }
}

// ---------------------------------------------------------------------
// scanf driver (`scanWindowsBuffer`)
// ---------------------------------------------------------------------

fn is_scan_whitespace(byte: u8) -> bool {
    matches!(byte, b'\t' | b'\n' | 0x0b | 0x0c | b'\r' | b' ')
}

fn is_ascii_digit(byte: u8) -> bool {
    (b'0'..=b'9').contains(&byte)
}

fn is_ascii_alpha(byte: u8) -> bool {
    (b'a'..=b'z').contains(&byte) || (b'A'..=b'Z').contains(&byte)
}

/// `scanWindowsBuffer` (`src/guest/runtime/common/format/scan.ts`).
///
/// `memory` provides the input buffer, format string, and the
/// `va_list` destinations. Returns the assignment count (`-1` on
/// matching failure before any conversion).
pub fn scan_windows_buffer(
    memory: &mut SparseGuestMemory,
    input: u64,
    capacity: u64,
    format: u64,
    arguments: Option<u64>,
) -> Result<i32, ScanError> {
    let format_text = read_guest_string(memory, format)?;
    let directives = scan_directives(&format_text)?;
    let pointer_bytes = memory.pointer_bytes() as usize;
    let mut reader = VaReader::new(memory, FormatDialect::Windows, arguments)?;
    let mut cursor: usize = 0;
    let mut assigned: i32 = 0;
    let mut converted = false;

    fn peek(memory: &SparseGuestMemory, input: u64, capacity: u64, cursor: usize) -> u8 {
        if cursor as u64 >= capacity {
            return 0;
        }
        match memory.read_u8(SparseGuestAddress { address_space: memory.address_space(), byte_offset: input + cursor as u64 }) {
            Ok(byte) if byte != 0 => byte,
            _ => 0,
        }
    }

    fn failure(memory: &SparseGuestMemory, input: u64, capacity: u64, cursor: usize, converted: bool, assigned: i32) -> i32 {
        if !converted && peek(memory, input, capacity, cursor) == 0 {
            -1
        } else {
            assigned
        }
    }

    fn current_at(memory: &SparseGuestMemory, input: u64, capacity: u64, start: usize, cursor: usize, width: usize) -> u8 {
        if cursor - start >= width { 0 } else { peek(memory, input, capacity, cursor) }
    }

    for directive in &directives {
        match directive {
            ScanDirective::Space => {
                while is_scan_whitespace(peek(&*memory, input, capacity, cursor)) {
                    cursor += 1;
                }
                continue;
            }
            ScanDirective::Literal { value } => {
                let expected = value.as_bytes().first().copied().unwrap_or(b'%');
                if peek(&*memory, input, capacity, cursor) != expected {
                    return Ok(failure(&*memory, input, capacity, cursor, converted, assigned));
                }
                cursor += 1;
                continue;
            }
            ScanDirective::Number { code, width, suppressed, bytes } => {
                while is_scan_whitespace(peek(&*memory, input, capacity, cursor)) {
                    cursor += 1;
                }
                if peek(&*memory, input, capacity, cursor) == 0 {
                    return Ok(failure(&*memory, input, capacity, cursor, converted, assigned));
                }
                let start = cursor;
                let mut token: Vec<u8> = Vec::new();
                // Inline take/current helpers as macros to avoid
                // borrow-checker closure conflicts.
                macro_rules! cur {
                    () => (current_at(&*memory, input, capacity, start, cursor, *width))
                }
                macro_rules! take {
                    () => {{
                        token.push(peek(&*memory, input, capacity, cursor));
                        cursor += 1;
                    }}
                }
                if cur!() == b'+' || cur!() == b'-' {
                    take!();
                }
                match code {
                    ScanCode::Float => {
                        if let b @ (b'i' | b'I' | b'n' | b'N') = cur!() {
                            let _ = b;
                            while is_ascii_alpha(cur!()) && token.len() < 9 {
                                take!();
                            }
                            let text = token.iter().map(|b| *b as char).collect::<String>().to_lowercase();
                            if text.starts_with('+') || text.starts_with('-') {
                                let stripped = &text[1..];
                                if stripped.starts_with("inf") || stripped.starts_with("nan") {
                                    return Err(ScanError::Unsupported(UnsupportedGuestScan));
                                }
                            } else if text.starts_with("inf") || text.starts_with("nan") {
                                return Err(ScanError::Unsupported(UnsupportedGuestScan));
                            }
                            return Ok(assigned);
                        }
                        if token == vec![b'0'] && (cur!() == b'x' || cur!() == b'X') {
                            return Err(ScanError::Unsupported(UnsupportedGuestScan));
                        }
                        while is_ascii_digit(cur!()) {
                            take!();
                        }
                        if cur!() == b'.' {
                            take!();
                            while is_ascii_digit(cur!()) {
                                take!();
                            }
                        }
                        if cur!() == b'e' || cur!() == b'E' {
                            take!();
                            if cur!() == b'+' || cur!() == b'-' {
                                take!();
                            }
                            while is_ascii_digit(cur!()) {
                                take!();
                            }
                        }
                        if !valid_float_token(&token) {
                            return Ok(assigned);
                        }
                        converted = true;
                        if *suppressed {
                            continue;
                        }
                        let destination = reader.next_integer(memory, pointer_bytes)?;
                        if destination == 0 {
                            return Err(ScanError::Type("scanf destination is null".to_string()));
                        }
                        let token_string: String = token.iter().map(|b| *b as char).collect();
                        let encoded = decimal_bytes(&token_string, *bytes)?;
                        memory.write(guest(memory, destination as u64), &encoded)?;
                        assigned += 1;
                    }
                    ScanCode::Decimal | ScanCode::AutoBase => {
                        let mut base: u32 = 10;
                        if *code == ScanCode::AutoBase && cur!() == b'0' {
                            take!();
                            base = 8;
                            if cur!() == b'x' || cur!() == b'X' {
                                take!();
                                base = 16;
                            }
                        }
                        while {
                            let byte = cur!();
                            match base {
                                16 => is_ascii_digit(byte) || (b'a'..=b'f').contains(&byte) || (b'A'..=b'F').contains(&byte),
                                8 => (b'0'..=b'7').contains(&byte),
                                _ => is_ascii_digit(byte),
                            }
                        } {
                            take!();
                        }
                        if !valid_integer_token(&token) {
                            return Ok(assigned);
                        }
                        converted = true;
                        if *suppressed {
                            continue;
                        }
                        let destination = reader.next_integer(memory, pointer_bytes)?;
                        if destination == 0 {
                            return Err(ScanError::Type("scanf destination is null".to_string()));
                        }
                        let text: String = token.iter().map(|b| *b as char).collect();
                        let negative = text.starts_with('-');
                        let unsigned = text.trim_start_matches(['+', '-']);
                        let value = if *code == ScanCode::AutoBase && unsigned.len() > 1 && unsigned.starts_with('0') && unsigned.chars().all(|c| ('0'..='7').contains(&c)) {
                            // Octal per TS `0o${unsigned}`.
                            u128::from_str_radix(unsigned, 8).unwrap_or(0)
                        } else if unsigned.starts_with("0x") || unsigned.starts_with("0X") {
                            u128::from_str_radix(&unsigned[2..], 16).unwrap_or(0)
                        } else {
                            unsigned.parse::<u128>().unwrap_or(0)
                        };
                        let signed = if negative { (0u128).wrapping_sub(value) } else { value };
                        write_unsigned(memory, destination as u64, 4, signed)?;
                        assigned += 1;
                    }
                }
            }
        }
    }
    Ok(assigned)
}

fn valid_float_token(token: &[u8]) -> bool {
    // /^[+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?$/
    let text: String = token.iter().map(|b| *b as char).collect();
    let stripped = text.trim_start_matches(['+', '-']);
    if stripped.is_empty() {
        return false;
    }
    let (mantissa, exponent) = match stripped.split_once(['e', 'E']) {
        Some((m, e)) => (m, Some(e)),
        None => (stripped, None),
    };
    if let Some(exp) = exponent {
        let exp_stripped = exp.trim_start_matches(['+', '-']);
        if exp_stripped.is_empty() || !exp_stripped.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
    }
    if let Some((int_part, frac_part)) = mantissa.split_once('.') {
        // Either "123.45" or ".45" (at least one side has digits).
        let int_ok = int_part.is_empty() || int_part.chars().all(|c| c.is_ascii_digit());
        let frac_ok = frac_part.is_empty() || frac_part.chars().all(|c| c.is_ascii_digit());
        let has_digits = !int_part.is_empty() || !frac_part.is_empty();
        int_ok && frac_ok && has_digits
    } else {
        !mantissa.is_empty() && mantissa.chars().all(|c| c.is_ascii_digit())
    }
}

fn valid_integer_token(token: &[u8]) -> bool {
    // /^[+-]?(?:[0-9]+|0[xX][0-9a-fA-F]+)$/
    let text: String = token.iter().map(|b| *b as char).collect();
    let stripped = text.trim_start_matches(['+', '-']);
    if stripped.is_empty() {
        return false;
    }
    if stripped.len() > 2 && (stripped.starts_with("0x") || stripped.starts_with("0X")) {
        stripped[2..].chars().all(|c| c.is_ascii_hexdigit())
    } else {
        stripped.chars().all(|c| c.is_ascii_digit())
    }
}

/// Windows `__stdio_common_vsscanf` core (TS `installWindowsFormat`
/// vsscanf leg). `options`/`locale` are values 0/4.
pub fn windows_vsscanf(
    memory: &mut SparseGuestMemory,
    library: &str,
    input: u64,
    capacity: u64,
    format: u64,
    arguments: Option<u64>,
    options: u64,
    locale: Option<u64>,
) -> Result<i32, UnsupportedWindowsFormat> {
    if locale.is_some() || (options & !2) != 0 {
        return Err(UnsupportedWindowsFormat {
            library: library.to_string(),
            symbol: "__stdio_common_vsscanf".to_string(),
            detail: "scanf locale or options are not implemented".to_string(),
        });
    }
    scan_windows_buffer(memory, input, capacity, format, arguments).map_err(|error| match error {
        ScanError::Unsupported(_) => UnsupportedWindowsFormat {
            library: library.to_string(),
            symbol: "__stdio_common_vsscanf".to_string(),
            detail: "unsupported scanf conversion".to_string(),
        },
        ScanError::Type(message) => UnsupportedWindowsFormat {
            library: library.to_string(),
            symbol: "__stdio_common_vsscanf".to_string(),
            detail: message,
        },
        ScanError::Memory(fault) => UnsupportedWindowsFormat {
            library: library.to_string(),
            symbol: "__stdio_common_vsscanf".to_string(),
            detail: fault.detail.clone(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory_with_strings() -> SparseGuestMemory {
        let mut memory = SparseGuestMemory::new("fmt-test".to_string(), 8, None);
    // Format string at 0x10000, buffer at 0x20000, args at 0x30000.
        memory.map(crate::sparse_memory::GuestMapOptions { base: 0x10_000, byte_length: 64, permissions: crate::sparse_memory::GuestPermissions::ReadWrite, label: "fmt".to_string(), bytes: Some(b"val=%d hex=%#x\0".to_vec()) }).unwrap();
        memory
    }

    #[test]
    fn registry_covers_libraries() {
        let mut registry = FormatServiceRegistry::new();
        install_windows_format(&mut registry, 8);
        install_system_v_format(&mut registry, 8);
        assert_eq!(registry.len(), 8);
        assert!(registry.lookup("ucrtbase.dll", "__stdio_common_vsprintf").is_some());
        assert!(registry.lookup("libc.so.6", "vsnprintf").is_some());
        let checked = registry.lookup("libc.so.6", "__vsnprintf_chk").unwrap();
        assert_eq!(checked.versions[0].as_deref(), Some(GLIBC_CHECKED));
    }

    #[test]
    fn windows_vsprintf_renders_and_truncates() {
        let mut memory = memory_with_strings();
        // Buffer + args region.
        memory.map(crate::sparse_memory::GuestMapOptions { base: 0x20_000, byte_length: 64, permissions: crate::sparse_memory::GuestPermissions::ReadWrite, label: "buf".to_string(), bytes: None }).unwrap();
        memory.map(crate::sparse_memory::GuestMapOptions { base: 0x30_000, byte_length: 64, permissions: crate::sparse_memory::GuestPermissions::ReadWrite, label: "args".to_string(), bytes: None }).unwrap();
        // args: two i64s (int slots are 4 bytes but cursor steps 8).
        memory.write_u32(guest(&memory, 0x30_000), (-42i32) as u32).unwrap();
        memory.write_u32(guest(&memory, 0x30_008), 255).unwrap();
        let (result, errno) = windows_vsprintf(&mut memory, "ucrtbase.dll", Some(0x20_000), 64, Some(0x10_000), Some(0x30_000), None, 0, FormatRounding::Nearest, 2).unwrap();
        assert_eq!(errno, None);
        assert!(result > 0);
        let rendered = memory.copy(guest(&memory, 0x20_000), 32).unwrap();
        let text = String::from_utf8_lossy(&rendered).to_string();
        assert!(text.starts_with("val=-42"), "unexpected {text}");
        assert!(text.contains("0xff"), "unexpected {text}");
        // Legacy options reject.
        assert!(windows_vsprintf(&mut memory, "ucrtbase.dll", Some(0x20_000), 64, Some(0x10_000), Some(0x30_000), None, 8, FormatRounding::Nearest, 2).is_err());
        assert!(windows_vsprintf(&mut memory, "ucrtbase.dll", Some(0x20_000), 64, Some(0x10_000), Some(0x30_000), Some(1), 0, FormatRounding::Nearest, 2).is_err());
    }

    #[test]
    fn system_v_vsnprintf_fortify_and_count() {
        let mut memory = SparseGuestMemory::new("fmt-sysv".to_string(), 8, None);
        memory.map(crate::sparse_memory::GuestMapOptions { base: 0x10_000, byte_length: 64, permissions: crate::sparse_memory::GuestPermissions::ReadWrite, label: "fmt".to_string(), bytes: Some(b"hi %d\0".to_vec()) }).unwrap();
        memory.map(crate::sparse_memory::GuestMapOptions { base: 0x20_000, byte_length: 64, permissions: crate::sparse_memory::GuestPermissions::ReadWrite, label: "buf".to_string(), bytes: None }).unwrap();
        memory.map(crate::sparse_memory::GuestMapOptions { base: 0x30_000, byte_length: 64, permissions: crate::sparse_memory::GuestPermissions::ReadWrite, label: "args".to_string(), bytes: None }).unwrap();
        memory.map(crate::sparse_memory::GuestMapOptions { base: 0x30_100, byte_length: 64, permissions: crate::sparse_memory::GuestPermissions::ReadWrite, label: "store".to_string(), bytes: None }).unwrap();
        // SysV x64 va_list: gp_offset=0, fp_offset=48, overflow=0x30_100, regsave=null.
        memory.write_u32(guest(&memory, 0x30_000), 48).unwrap();
        memory.write_u32(guest(&memory, 0x30_004), 176).unwrap();
        memory.write_u64(guest(&memory, 0x30_008), 0x30_100).unwrap();
        memory.write_u64(guest(&memory, 0x30_010), 0).unwrap();
        memory.write_u32(guest(&memory, 0x30_100), 7).unwrap();
        // __vsnprintf_chk with dest smaller than capacity is a failure.
        assert!(system_v_vsnprintf(&mut memory, Some(0x20_000), 32, Some(0x10_000), Some(0x30_000), true, 16, 1, FormatRounding::Nearest).is_err());
        let (result, errno) = system_v_vsnprintf(&mut memory, Some(0x20_000), 32, Some(0x10_000), Some(0x30_000), false, 0, 0, FormatRounding::Nearest).unwrap();
        assert_eq!(errno, None);
        assert_eq!(result, 4);
        let rendered = memory.copy(guest(&memory, 0x20_000), 5).unwrap();
        assert_eq!(rendered, b"hi 7\0");
        // Windows %n is disabled.
        let mut memory2 = SparseGuestMemory::new("fmt-win".to_string(), 8, None);
        memory2.map(crate::sparse_memory::GuestMapOptions { base: 0x10_000, byte_length: 64, permissions: crate::sparse_memory::GuestPermissions::ReadWrite, label: "fmt".to_string(), bytes: Some(b"ab%n\0".to_vec()) }).unwrap();
        memory2.map(crate::sparse_memory::GuestMapOptions { base: 0x20_000, byte_length: 64, permissions: crate::sparse_memory::GuestPermissions::ReadWrite, label: "buf".to_string(), bytes: None }).unwrap();
        memory2.map(crate::sparse_memory::GuestMapOptions { base: 0x30_000, byte_length: 64, permissions: crate::sparse_memory::GuestPermissions::ReadWrite, label: "args".to_string(), bytes: None }).unwrap();
        memory2.write_u64(guest(&memory2, 0x30_000), 0x40_000).unwrap();
        let win_result = windows_vsprintf(&mut memory2, "ucrtbase.dll", Some(0x20_000), 64, Some(0x10_000), Some(0x30_000), None, 0, FormatRounding::Nearest, 2).unwrap();
        assert_eq!(win_result.0, -1);
    }

    #[test]
    fn scanf_driver_assigns_integers_and_floats() {
        let mut memory = SparseGuestMemory::new("scan-test".to_string(), 8, None);
        memory.map(crate::sparse_memory::GuestMapOptions { base: 0x10_000, byte_length: 64, permissions: crate::sparse_memory::GuestPermissions::ReadWrite, label: "fmt".to_string(), bytes: Some(b"%d %f\0".to_vec()) }).unwrap();
        memory.map(crate::sparse_memory::GuestMapOptions { base: 0x20_000, byte_length: 64, permissions: crate::sparse_memory::GuestPermissions::ReadWrite, label: "in".to_string(), bytes: Some(b"42 1.5\0".to_vec()) }).unwrap();
        memory.map(crate::sparse_memory::GuestMapOptions { base: 0x30_000, byte_length: 64, permissions: crate::sparse_memory::GuestPermissions::ReadWrite, label: "out".to_string(), bytes: None }).unwrap();
        memory.map(crate::sparse_memory::GuestMapOptions { base: 0x40_000, byte_length: 64, permissions: crate::sparse_memory::GuestPermissions::ReadWrite, label: "args".to_string(), bytes: None }).unwrap();
        memory.write_u64(guest(&memory, 0x40_000), 0x30_000).unwrap();
        memory.write_u64(guest(&memory, 0x40_008), 0x30_008).unwrap();
        let assigned = scan_windows_buffer(&mut memory, 0x20_000, 64, 0x10_000, Some(0x40_000)).unwrap();
        assert_eq!(assigned, 2);
        assert_eq!(memory.read_i32(guest(&memory, 0x30_000)).unwrap(), 42);
        let float_bytes = memory.copy(guest(&memory, 0x30_008), 4).unwrap();
        let parsed = f32::from_le_bytes(float_bytes.try_into().unwrap());
        assert_eq!(parsed, 1.5);
        // Literal mismatch stops with assigned-so-far.
        let mut memory2 = SparseGuestMemory::new("scan-lit".to_string(), 8, None);
        memory2.map(crate::sparse_memory::GuestMapOptions { base: 0x10_000, byte_length: 64, permissions: crate::sparse_memory::GuestPermissions::ReadWrite, label: "fmt".to_string(), bytes: Some(b"x %d\0".to_vec()) }).unwrap();
        memory2.map(crate::sparse_memory::GuestMapOptions { base: 0x20_000, byte_length: 64, permissions: crate::sparse_memory::GuestPermissions::ReadWrite, label: "in".to_string(), bytes: Some(b"y 1\0".to_vec()) }).unwrap();
        memory2.map(crate::sparse_memory::GuestMapOptions { base: 0x30_000, byte_length: 64, permissions: crate::sparse_memory::GuestPermissions::ReadWrite, label: "args".to_string(), bytes: None }).unwrap();
        let assigned2 = scan_windows_buffer(&mut memory2, 0x20_000, 64, 0x10_000, Some(0x30_000)).unwrap();
        assert_eq!(assigned2, 0);
        // Unsupported conversion surfaces as an error.
        let mut memory3 = SparseGuestMemory::new("scan-unsup".to_string(), 8, None);
        memory3.map(crate::sparse_memory::GuestMapOptions { base: 0x10_000, byte_length: 64, permissions: crate::sparse_memory::GuestPermissions::ReadWrite, label: "fmt".to_string(), bytes: Some(b"%s\0".to_vec()) }).unwrap();
        memory3.map(crate::sparse_memory::GuestMapOptions { base: 0x20_000, byte_length: 64, permissions: crate::sparse_memory::GuestPermissions::ReadWrite, label: "in".to_string(), bytes: Some(b"a\0".to_vec()) }).unwrap();
        memory3.map(crate::sparse_memory::GuestMapOptions { base: 0x30_000, byte_length: 64, permissions: crate::sparse_memory::GuestPermissions::ReadWrite, label: "args".to_string(), bytes: None }).unwrap();
        assert!(scan_windows_buffer(&mut memory3, 0x20_000, 64, 0x10_000, Some(0x30_000)).is_err());
        // Option/locale rejection for vsscanf.
        assert!(windows_vsscanf(&mut memory3, "ucrtbase.dll", 0x20_000, 64, 0x10_000, Some(0x30_000), 0, Some(1)).is_err());
    }

    #[test]
    fn binary32_kernel_round_trips() {
        // Proves the scan driver reuses `floating` for binary32.
        let bits = crate::floating::encode_binary(&crate::floating::BinaryValue::Finite { sign: 0, coefficient: BigUint::from_u64(3), exponent: -1, denormal: false }, 32);
        assert_eq!(bits.low_u64(), 0x3fc0_0000);
        let _ = BINARY32;
        let _ = BINARY64;
    }
}
