// SPDX-License-Identifier: GPL-2.0-or-later
//! System V libc core: heap, memory/string, math, time, stdio and C-locale
//! classification.
//! Port of `src/guest/runtime/system-v/libc.ts` (`installLibc`),
//! `src/guest/runtime/system-v/stdio.ts` (`SystemVStdio`,
//! `SystemVFileLayout`) and the `C`-locale ctype tables of
//! `src/guest/runtime/system-v/locale.ts` (`mask` and the `__ctype_*_loc`
//! tables). `SystemVGuestRuntime` itself (ELF load, dispatch, TLS) is not
//! part of this port.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod system_v_libc;` to
//! `crates/quake-guest/src/lib.rs` next to `pub mod system_v_coverage;`.
//!
//! All functions operate on a flat guest byte slice plus `usize` byte
//! offsets. `GuestCallValue` pointers map to offsets through
//! [`libc_pointer_offset`]. Error reporting mirrors the TS host: `errno`
//! values are returned, [`SystemVHeap::errno`] holds the thread errno and
//! buffer-overflow / invalid-allocation cases are `Err(String)`.
//!
//! FILE seek/open and the FILE virtual operations other than `sync` /
//! `overflow` remain unsupported in TS and here; see `unresolved` for the
//! orchestrator. The C++ iostream / facet vtables of `iostream.ts` are not
//! in this file (they need the `CxxAbiData` vtable allocator).

use std::collections::HashMap;

/// `libc.so.6` version for the default `installLibc` services.
pub const GLIBC_BASE_32: &str = "GLIBC_2.0";
/// `libc.so.6` version for the default 64-bit `installLibc` services.
pub const GLIBC_BASE_64: &str = "GLIBC_2.2.5";
/// `libc.so.6` version for `__memcpy_chk`-family services.
pub const GLIBC_CHECKED: &str = "GLIBC_2.3.4";
/// `ld-linux-x86-64.so.2` version for `__tls_get_addr`.
pub const GLIBC_TLS: &str = "GLIBC_2.3";
/// `libc.so.6` version for `__stack_chk_fail`.
pub const GLIBC_STACK_CHK: &str = "GLIBC_2.4";
/// `libm.so.6` version for `__atan2_finite`.
pub const GLIBC_ATAN2_FINITE: &str = "GLIBC_2.15";
/// `libc.so.6` version for the `__ctype_*_loc` services.
pub const GLIBC_CTYPE: &str = "GLIBC_2.3";
/// Size limit shared by `host.allocate` / `count` (`0x10000000`).
pub const MAX_ALLOCATION: usize = 0x1000_0000;
/// `stringLength` / `readString` checked maximum (`1048576`).
pub const MAX_STRING: usize = 1_048_576;
/// `SystemVStdio` output buffer size (`8192`).
pub const STDIO_BUFFER_BYTES: usize = 8192;

/// Linux errno values used by the ported services.
pub mod sys_err {
    /// `ENOMEM` (`calloc` overflow).
    pub const ENOMEM: i32 = 12;
    /// `EINVAL` (`strtol` invalid radix).
    pub const EINVAL: i32 = 22;
    /// `ERANGE` (`strtol` overflow).
    pub const ERANGE: i32 = 34;
    /// `EBADF` (stdio descriptor misuse).
    pub const EBADF: i32 = 9;
    /// `EIO` (stdio write/flush failure).
    pub const EIO: i32 = 5;
    /// `EILSEQ` / `ELSEQ` slot used by TS `stdio.ts` for wide errors.
    pub const EILSEQ: i32 = 84;
}

/// `SystemVFileLayout` in `src/guest/runtime/system-v/stdio.ts`:
/// `systemVFileLayout(width)` field offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemVFileLayout {
    pub size: usize,
    pub descriptor: usize,
    pub mode: usize,
    pub lock: usize,
    pub offset: usize,
    pub wide_data: usize,
    pub old_offset: usize,
}

/// `systemVFileLayout`: FILE field offsets for pointer widths 4 and 8.
pub fn system_v_file_layout(width: u8) -> SystemVFileLayout {
    match width {
        8 => SystemVFileLayout {
            size: 216,
            descriptor: 112,
            mode: 192,
            lock: 136,
            offset: 144,
            wide_data: 160,
            old_offset: 120,
        },
        _ => SystemVFileLayout {
            size: 148,
            descriptor: 56,
            mode: 104,
            lock: 72,
            offset: 76,
            wide_data: 88,
            old_offset: 64,
        },
    }
}

/// `installLibc` default version tag for a pointer width.
pub fn libc_version_base(pointer_bytes: usize) -> &'static str {
    if pointer_bytes == 4 {
        GLIBC_BASE_32
    } else {
        GLIBC_BASE_64
    }
}

// ---------------------------------------------------------------------------
// `GuestCallValue` argument extraction (`src/guest/runtime/common/memory.ts`)
// ---------------------------------------------------------------------------

/// `argument`: fetch argument `index` or fail with the TS type error.
pub fn libc_argument(
    args: &[quake_contracts::execution::GuestCallValue],
    index: usize,
) -> Result<quake_contracts::execution::GuestCallValue, String> {
    args.get(index)
        .cloned()
        .ok_or_else(|| format!("Missing guest argument {index}"))
}

/// `integer`: decode an integer `GuestCallValue` as `i64`.
pub fn libc_integer(
    args: &[quake_contracts::execution::GuestCallValue],
    index: usize,
) -> Result<i64, String> {
    use quake_contracts::execution::GuestCallValue as V;
    match libc_argument(args, index)? {
        V::Int32(v) => Ok(v as i64),
        V::Uint32(v) => Ok(v as i64),
        V::Int64(v) => Ok(v),
        V::Uint64(v) => {
            if v > i64::MAX as u64 {
                Err("Guest integer out of range".to_string())
            } else {
                Ok(v as i64)
            }
        }
        _ => Err("Guest integer required".to_string()),
    }
}

/// `count`: integer bounded to `[0, 0x10000000]` (`RangeError` on overflow).
pub fn libc_count(
    args: &[quake_contracts::execution::GuestCallValue],
    index: usize,
) -> Result<usize, String> {
    let value = libc_integer(args, index)?;
    if value < 0 || value > MAX_ALLOCATION as i64 {
        return Err("Guest byte count exceeds runtime allocation limit".to_string());
    }
    Ok(value as usize)
}

/// `pointer`: decode a pointer `GuestCallValue` to its `byte_offset`.
pub fn libc_pointer_offset(
    args: &[quake_contracts::execution::GuestCallValue],
    index: usize,
) -> Result<Option<i64>, String> {
    use quake_contracts::execution::GuestCallValue as V;
    match libc_argument(args, index)? {
        V::Pointer(value) => value.map(|a| a.byte_offset).map_or(Ok(None), |o| Ok(Some(o))),
        _ => Err("Guest pointer required".to_string()),
    }
}

/// `requiredPointer`: pointer that must be non-null.
pub fn libc_required_pointer(
    args: &[quake_contracts::execution::GuestCallValue],
    index: usize,
) -> Result<i64, String> {
    libc_pointer_offset(args, index)?.ok_or_else(|| "Nonnull guest pointer required".to_string())
}

/// `floating`: float32/float64 argument widened to `f64`.
pub fn libc_floating(
    args: &[quake_contracts::execution::GuestCallValue],
    index: usize,
) -> Result<f64, String> {
    use quake_contracts::execution::GuestCallValue as V;
    match libc_argument(args, index)? {
        V::Float32(v) => Ok(v as f64),
        V::Float64(v) => Ok(v),
        _ => Err("System V floating argument required".to_string()),
    }
}

/// Guest byte offset to slice index. `offset == len` is the one-past-end
/// position and is accepted so zero-length ranges at the end validate;
/// non-empty ranges are additionally checked by callers.
pub fn offset_index(memory: &[u8], offset: i64) -> Result<usize, String> {
    if offset < 0 || offset as usize > memory.len() {
        return Err(format!("guest offset {offset} outside memory"));
    }
    Ok(offset as usize)
}

/// Checked `[offset, offset + size)` range inside `memory`.
pub fn checked_range(memory: &[u8], offset: usize, size: usize) -> Result<(), String> {
    if offset.checked_add(size).is_none_or(|end| end > memory.len()) {
        return Err(format!("guest range {offset}..{} is out of range", offset + size));
    }
    Ok(())
}

/// Null-or-offset with bounds check: `None` stays null.
pub fn offset_or_null(memory: &[u8], offset: Option<i64>) -> Result<Option<usize>, String> {
    match offset {
        None => Ok(None),
        Some(value) => Ok(Some(offset_index(memory, value)?)),
    }
}

// ---------------------------------------------------------------------------
// Heap: `malloc` / `calloc` / `free` / `realloc` (`SystemVGuestRuntime`)
// ---------------------------------------------------------------------------

/// Bump allocator mirroring `SystemVGuestRuntime.allocate` / `free` /
/// `realloc` over a flat guest slice. `memory` is the guest address space;
/// allocations append bytes and `free` only retires the live map (the TS
/// runtime unmaps, so later copies of that range fault instead).
pub struct SystemVHeap {
    memory: Vec<u8>,
    live: HashMap<usize, usize>,
    /// Thread `errno` (`runtime.errno`).
    pub errno: i32,
}

impl SystemVHeap {
    /// Empty guest space.
    pub fn new() -> Self {
        Self::with_memory(Vec::new())
    }

    /// Guest space from an existing flat buffer (base 0).
    pub fn with_memory(memory: Vec<u8>) -> Self {
        Self {
            live: HashMap::new(),
            memory,
            errno: 0,
        }
    }

    /// Borrow the guest space.
    pub fn memory(&self) -> &[u8] {
        &self.memory
    }

    /// Borrow the guest space mutably (tests write guest bytes here).
    pub fn memory_mut(&mut self) -> &mut Vec<u8> {
        &mut self.memory
    }

    /// Owned guest space.
    pub fn into_memory(self) -> Vec<u8> {
        self.memory
    }

    /// `host.allocate(size)`: `max(size, 1)` bytes, size limit
    /// `0x10000000`; failure is `Err` (TS throws `RangeError`).
    pub fn allocate(&mut self, size: usize) -> Result<usize, String> {
        if size > MAX_ALLOCATION {
            return Err("System V guest allocation exceeds supported size".to_string());
        }
        let actual = size.max(1);
        let base = self.memory.len();
        self.memory.resize(base + actual, 0);
        self.live.insert(base, actual);
        Ok(base)
    }

    /// `host.free(address)`: `None` is a no-op; an unknown address is `Err`.
    pub fn free(&mut self, address: Option<usize>) -> Result<(), String> {
        let Some(address) = address else {
            return Ok(());
        };
        if self.live.remove(&address).is_none() {
            return Err("System V free of a non-live allocation".to_string());
        }
        Ok(())
    }

    /// `host.allocationSize(address)`.
    pub fn allocation_size(&self, address: usize) -> Option<usize> {
        self.live.get(&address).copied()
    }

    /// `malloc`: `size` bytes; returns the base offset.
    pub fn malloc(&mut self, size: usize) -> Result<usize, String> {
        self.allocate(size)
    }

    /// `calloc`: `count * size` zeroed bytes; overflow past the limit sets
    /// `ENOMEM` and returns `None` (TS returns a null pointer).
    pub fn calloc(&mut self, count: usize, size: usize) -> Option<usize> {
        let total = count.checked_mul(size);
        match total {
            Some(total) if total <= MAX_ALLOCATION => self.allocate(total).ok(),
            _ => {
                self.errno = sys_err::ENOMEM;
                None
            }
        }
    }

    /// `realloc`: `size == 0` with a live base frees it and returns `None`;
    /// reallocating a non-live base is `Err`; otherwise copies
    /// `min(size, old_size)` bytes to a fresh allocation and frees the old.
    pub fn realloc(&mut self, old: Option<usize>, size: usize) -> Result<Option<usize>, String> {
        if size == 0 && old.is_some() {
            self.free(old)?;
            return Ok(None);
        }
        let old_size = match old {
            None => 0,
            Some(base) => self
                .allocation_size(base)
                .ok_or_else(|| "System V realloc of non-live allocation".to_string())?,
        };
        let next = self.allocate(size)?;
        if let Some(base) = old {
            let shared = size.min(old_size);
            let bytes: Vec<u8> = self.memory[base..base + shared].to_vec();
            self.memory[next..next + shared].copy_from_slice(&bytes);
            self.free(Some(base))?;
        }
        Ok(Some(next))
    }
}

impl Default for SystemVHeap {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Memory core: `memcpy` / `memmove` / `memset` / `memcmp` (`installLibc`)
// ---------------------------------------------------------------------------

/// `memcpy` / `memmove` without the `__*_chk` object-size check.
/// Zero length returns `destination` (possibly null) with no checks.
pub fn libc_mem_copy(
    memory: &mut [u8],
    destination: Option<usize>,
    source: Option<usize>,
    length: usize,
) -> Result<Option<usize>, String> {
    if length == 0 {
        return Ok(destination);
    }
    let destination = destination.ok_or_else(|| "Nonnull guest memory arguments required".to_string())?;
    let source = source.ok_or_else(|| "Nonnull guest memory arguments required".to_string())?;
    checked_range(memory, destination, length)?;
    checked_range(memory, source, length)?;
    let mut bytes = memory[source..source + length].to_vec();
    memory[destination..destination + length].copy_from_slice(&bytes);
    bytes.clear();
    Ok(Some(destination))
}

/// `__memcpy_chk` / `__memmove_chk`: `length > dest_len` is an overflow
/// error (`<name> detected guest buffer overflow`).
pub fn libc_mem_copy_checked(
    memory: &mut [u8],
    name: &str,
    destination: Option<usize>,
    source: Option<usize>,
    length: usize,
    dest_len: usize,
) -> Result<Option<usize>, String> {
    if length > dest_len {
        return Err(format!("{name} detected guest buffer overflow"));
    }
    libc_mem_copy(memory, destination, source, length)
}

/// `memset`: fill `length` bytes with `value & 255`. Zero length returns
/// the destination with no checks.
pub fn libc_mem_set(
    memory: &mut [u8],
    destination: Option<usize>,
    value: u8,
    length: usize,
) -> Result<Option<usize>, String> {
    if length == 0 {
        return Ok(destination);
    }
    let destination = destination.ok_or_else(|| "Nonnull memset destination required".to_string())?;
    checked_range(memory, destination, length)?;
    for slot in memory.iter_mut().skip(destination).take(length) {
        *slot = value;
    }
    Ok(Some(destination))
}

/// `memcmp`: first differing byte as `left - right`, or 0.
pub fn libc_mem_cmp(
    memory: &[u8],
    left: usize,
    right: usize,
    length: usize,
) -> Result<i32, String> {
    if length == 0 {
        return Ok(0);
    }
    checked_range(memory, left, length)?;
    checked_range(memory, right, length)?;
    for offset in 0..length {
        let a = memory[left + offset] as i32;
        let b = memory[right + offset] as i32;
        if a != b {
            return Ok(a - b);
        }
    }
    Ok(0)
}

/// NUL-terminated string bytes at `address` (`readString` latin1 body).
pub fn read_cstr(memory: &[u8], address: usize) -> Result<Vec<u8>, String> {
    if address > memory.len() {
        return Err(format!("guest offset {address} outside memory"));
    }
    let mut out = Vec::new();
    let mut index = address;
    for _ in 0..MAX_STRING {
        if index >= memory.len() {
            return Err("Guest string exceeds checked maximum".to_string());
        }
        let byte = memory[index];
        if byte == 0 {
            return Ok(out);
        }
        out.push(byte);
        index += 1;
    }
    Err("Guest string exceeds checked maximum".to_string())
}

/// `stringLength` (`strlen` body).
pub fn libc_string_length(memory: &[u8], address: usize) -> Result<usize, String> {
    let mut length = 0;
    while address + length < memory.len() {
        if memory[address + length] == 0 {
            return Ok(length);
        }
        length += 1;
        if length >= MAX_STRING {
            return Err("Guest string exceeds checked maximum".to_string());
        }
    }
    Err("Guest string exceeds checked maximum".to_string())
}

// ---------------------------------------------------------------------------
// String core: `strcmp` / `strcpy` / `strcat` / `strncpy` / search / `strtok`
// ---------------------------------------------------------------------------

/// `compare` in `installLibc` (latin1 `charCode` differences).
pub fn libc_str_cmp_bytes(left: &[u8], right: &[u8]) -> i32 {
    let shared = left.len().min(right.len());
    for index in 0..shared {
        let a = left[index] as i32;
        let b = right[index] as i32;
        if a != b {
            return a - b;
        }
    }
    if left.len() == right.len() {
        0
    } else if left.len() < right.len() {
        -(right[shared] as i32)
    } else {
        left[shared] as i32
    }
}

/// `strcmp` over guest C strings.
pub fn libc_str_cmp(memory: &[u8], left: usize, right: usize) -> Result<i32, String> {
    let a = read_cstr(memory, left)?;
    let b = read_cstr(memory, right)?;
    Ok(libc_str_cmp_bytes(&a, &b))
}

/// `strcpy` / `stpcpy` / `strcat` core. `concatenate` appends at the end of
/// the destination string; `return_end` is the `stpcpy` variant. `name` is
/// the service name for the checked-overflow error.
pub fn libc_str_copy(
    memory: &mut [u8],
    name: &str,
    destination: usize,
    source: usize,
    concatenate: bool,
    return_end: bool,
    checked: Option<usize>,
) -> Result<usize, String> {
    let text = read_cstr(memory, source)?;
    let prefix = if concatenate {
        libc_string_length(memory, destination)?
    } else {
        0
    };
    if let Some(dest_len) = checked {
        if prefix + text.len() + 1 > dest_len {
            return Err(format!("{name} detected guest buffer overflow"));
        }
    }
    let start = destination + prefix;
    checked_range(memory, start, text.len() + 1)?;
    memory[start..start + text.len()].copy_from_slice(&text);
    memory[start + text.len()] = 0;
    if return_end {
        Ok(destination + text.len())
    } else {
        Ok(destination)
    }
}

/// `strncpy`: copy at most `length` bytes, zero-padding the rest; zero
/// length returns the destination with no checks.
pub fn libc_str_ncopy(
    memory: &mut [u8],
    destination: Option<usize>,
    source: usize,
    length: usize,
) -> Result<Option<usize>, String> {
    if length == 0 {
        return Ok(destination);
    }
    let destination = destination.ok_or_else(|| "Nonnull strncpy destination required".to_string())?;
    checked_range(memory, destination, length)?;
    if source > memory.len() {
        return Err(format!("guest offset {source} outside memory"));
    }
    let mut out = vec![0u8; length];
    for index in 0..length {
        let at = source + index;
        if at >= memory.len() {
            break;
        }
        let byte = memory[at];
        if byte == 0 {
            break;
        }
        out[index] = byte;
    }
    memory[destination..destination + length].copy_from_slice(&out);
    Ok(Some(destination))
}

/// `strchr` / `strrchr`: search the string plus its terminator (so searching
/// for `0` finds the NUL).
pub fn libc_str_chr(
    memory: &[u8],
    source: usize,
    needle: u8,
    from_end: bool,
) -> Result<Option<usize>, String> {
    let mut text = read_cstr(memory, source)?;
    text.push(0);
    let index = if from_end {
        text.iter().rposition(|b| *b == needle)
    } else {
        text.iter().position(|b| *b == needle)
    };
    Ok(index.map(|at| source + at))
}

/// `strstr`: substring search; an empty needle matches at the start.
pub fn libc_str_str(
    memory: &[u8],
    source: usize,
    needle: usize,
) -> Result<Option<usize>, String> {
    let text = read_cstr(memory, source)?;
    let needle = read_cstr(memory, needle)?;
    if needle.is_empty() {
        return Ok(Some(source));
    }
    Ok(text
        .windows(needle.len())
        .position(|window| window == needle.as_slice())
        .map(|at| source + at))
}

/// `strpbrk`: first byte of `source` contained in `set`.
pub fn libc_str_pbrk(
    memory: &[u8],
    source: usize,
    set: usize,
) -> Result<Option<usize>, String> {
    let text = read_cstr(memory, source)?;
    let set = read_cstr(memory, set)?;
    Ok(text
        .iter()
        .position(|byte| set.contains(byte))
        .map(|at| source + at))
}

/// `strtok` cursor (`tokenSlot` in `installLibc`).
pub type StrtokCursor = Option<usize>;

/// `strtok`: `source` is `None` to continue from `cursor`.
/// The delimiter byte is overwritten with NUL and `cursor` advances past it.
pub fn libc_str_tok(
    memory: &mut [u8],
    source: StrtokCursor,
    delimiters: usize,
    cursor: &mut StrtokCursor,
) -> Result<Option<usize>, String> {
    let source = source.or(*cursor);
    let Some(source) = source else {
        return Ok(None);
    };
    let delimiters = read_cstr(memory, delimiters)?;
    let text = read_cstr(memory, source)?;
    let mut start = 0;
    while start < text.len() && delimiters.contains(&text[start]) {
        start += 1;
    }
    if start == text.len() {
        *cursor = None;
        return Ok(None);
    }
    let mut end = start;
    while end < text.len() && !delimiters.contains(&text[end]) {
        end += 1;
    }
    if end < text.len() {
        let at = source + end;
        checked_range(memory, at, 1)?;
        memory[at] = 0;
        *cursor = Some(at + 1);
    } else {
        *cursor = None;
    }
    Ok(Some(source + start))
}

// ---------------------------------------------------------------------------
// `strtol` / `time` (`installLibc`)
// ---------------------------------------------------------------------------

/// `strtol` result: value, end offset (relative to `source`) and errno.
pub struct StrtolResult {
    pub value: i64,
    pub end: usize,
    pub errno: Option<i32>,
}

fn strtol_digit(byte: u8) -> i32 {
    match byte {
        b'0'..=b'9' => (byte - b'0') as i32,
        b'a'..=b'z' => (byte - b'a') as i32 + 10,
        b'A'..=b'Z' => (byte - b'A') as i32 + 10,
        _ => -1,
    }
}

/// `strtol` core over the NUL-terminated string at `source`. `pointer_bytes`
/// selects the TS `limit = 1 << (pointer_bytes * 8 - 1)` clamp. `errno`
/// mirrors `host.errno` writes (`EINVAL` / `ERANGE`).
pub fn libc_str_tol(
    memory: &[u8],
    source: usize,
    radix: i64,
    pointer_bytes: usize,
) -> Result<StrtolResult, String> {
    let text = read_cstr(memory, source)?;
    if radix != 0 && (radix < 2 || radix > 36) {
        return Ok(StrtolResult {
            value: 0,
            end: 0,
            errno: Some(sys_err::EINVAL),
        });
    }
    let mut radix = radix as i64;
    let mut index = 0;
    let is_space = |b: u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c);
    while index < text.len() && is_space(text[index]) {
        index += 1;
    }
    let mut sign: i128 = 1;
    if index < text.len() && (text[index] == b'-' || text[index] == b'+') {
        if text[index] == b'-' {
            sign = -1;
        }
        index += 1;
    }
    let hex_digit = text.get(index + 2).map(|b| strtol_digit(*b)).unwrap_or(-1);
    if (radix == 0 || radix == 16)
        && index + 1 < text.len()
        && text[index] == b'0'
        && (text[index + 1] == b'x' || text[index + 1] == b'X')
        && hex_digit >= 0
        && hex_digit < 16
    {
        radix = 16;
        index += 2;
    }
    if radix == 0 {
        radix = if text.get(index).copied().unwrap_or(0) == b'0' { 8 } else { 10 };
    }
    let first = index;
    let limit: u128 = 1u128 << (pointer_bytes * 8 - 1);
    let mut value: u128 = 0;
    while index < text.len() {
        let digit = strtol_digit(text[index]);
        if digit < 0 || digit as i64 >= radix {
            break;
        }
        if value <= limit {
            value = value * radix as u128 + digit as u128;
        }
        index += 1;
    }
    let end = if index == first { 0 } else { index };
    let signed = (value as i128) * sign;
    let limit_i = limit as i128;
    let (value_i, errno) = if signed < -limit_i || signed >= limit_i {
        (if signed < 0 { -limit_i } else { limit_i - 1 }, Some(sys_err::ERANGE))
    } else {
        (signed, None)
    };
    Ok(StrtolResult {
        value: value_i as i64,
        end,
        errno,
    })
}

/// `time`: store the clock reading and return it. `None` clock is the TS
/// `UnsupportedSystemVService` ("no deterministic clock capability").
pub fn libc_time(
    now_seconds: Option<i64>,
    destination: Option<usize>,
    memory: &mut [u8],
    pointer_bytes: usize,
) -> Result<i64, String> {
    let value = now_seconds
        .ok_or_else(|| "Unsupported System V guest service libc.so.6:time: no deterministic clock capability supplied".to_string())?;
    if let Some(dest) = destination {
        checked_range(memory, dest, pointer_bytes)?;
        if pointer_bytes == 4 {
            memory[dest..dest + 4].copy_from_slice(&(value as i32).to_le_bytes());
        } else {
            memory[dest..dest + 8].copy_from_slice(&value.to_le_bytes());
        }
    }
    Ok(value)
}

// ---------------------------------------------------------------------------
// `qsort` (`installLibc`): heapsort with a guest comparator callback
// ---------------------------------------------------------------------------

/// `qsort`: heapsort of `length` elements of `size` bytes at `base`.
/// `compare` receives the two element byte slices and returns `< 0` when
/// `left < right`. Length 0/1 and size 0 are no-ops (TS returns before the
/// null check); oversized extents are `Err`.
pub fn libc_qsort(
    memory: &mut [u8],
    base: usize,
    length: usize,
    size: usize,
    compare: &dyn Fn(&[u8], &[u8]) -> i32,
) -> Result<(), String> {
    if length < 2 || size == 0 {
        return Ok(());
    }
    if length.checked_mul(size).is_none_or(|total| total > MAX_ALLOCATION) {
        return Err("qsort range outside supported guest memory".to_string());
    }
    checked_range(memory, base, length * size)?;
    fn element<'a>(memory: &'a [u8], base: usize, index: usize, size: usize) -> &'a [u8] {
        let start = base + index * size;
        &memory[start..start + size]
    }
    fn less_at(
        memory: &[u8],
        base: usize,
        size: usize,
        compare: &dyn Fn(&[u8], &[u8]) -> i32,
        a: usize,
        b: usize,
    ) -> bool {
        compare(element(memory, base, a, size), element(memory, base, b, size)) < 0
    }
    fn swap(memory: &mut [u8], base: usize, size: usize, a: usize, b: usize) {
        let a_start = base + a * size;
        let b_start = base + b * size;
        let bytes: Vec<u8> = memory[a_start..a_start + size].to_vec();
        let other: Vec<u8> = memory[b_start..b_start + size].to_vec();
        memory[a_start..a_start + size].copy_from_slice(&other);
        memory[b_start..b_start + size].copy_from_slice(&bytes);
    }
    fn sift(
        memory: &mut [u8],
        base: usize,
        size: usize,
        compare: &dyn Fn(&[u8], &[u8]) -> i32,
        root: usize,
        end: usize,
    ) {
        let mut root = root;
        let mut child = root * 2 + 1;
        while child < end {
            if child + 1 < end && less_at(memory, base, size, compare, child, child + 1) {
                child += 1;
            }
            if !less_at(memory, base, size, compare, root, child) {
                break;
            }
            swap(memory, base, size, root, child);
            root = child;
            child = root * 2 + 1;
        }
    }
    let mut start = length / 2;
    while start > 0 {
        start -= 1;
        sift(memory, base, size, compare, start, length);
    }
    for end in (1..length).rev() {
        swap(memory, base, size, 0, end);
        sift(memory, base, size, compare, 0, end);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// `libm.so.6`: `sin` / `cos` / `ceil` / `floor` / `sqrt` / `fabs` (+`f`),
// `__atan2_finite`, `sincos`, `__isnanf`, `__stack_chk_fail`
// ---------------------------------------------------------------------------

/// Selected libm operation (mirrors the `installLibc` loop).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibmOp {
    Sin,
    Cos,
    Ceil,
    Floor,
    Sqrt,
    Fabs,
}

/// `Math.sin` etc. on the widened double value.
pub fn libm_apply(op: LibmOp, value: f64) -> f64 {
    match op {
        LibmOp::Sin => value.sin(),
        LibmOp::Cos => value.cos(),
        LibmOp::Ceil => value.ceil(),
        LibmOp::Floor => value.floor(),
        LibmOp::Sqrt => value.sqrt(),
        LibmOp::Fabs => value.abs(),
    }
}

/// `float32` service: double operation rounded to binary32 (`Math.fround`).
pub fn libm_apply_f32(op: LibmOp, value: f32) -> f32 {
    libm_apply(op, value as f64) as f32
}

/// `__atan2_finite`.
pub fn libm_atan2(a: f64, b: f64) -> f64 {
    a.atan2(b)
}

/// `sincos` / `sincosf` pair.
pub fn libm_sincos(value: f64) -> (f64, f64) {
    (value.sin(), value.cos())
}

/// `sincosf` pair (binary32).
pub fn libm_sincos_f32(value: f32) -> (f32, f32) {
    ((value as f64).sin() as f32, (value as f64).cos() as f32)
}

/// `__isnanf`.
pub fn libm_isnan(value: f64) -> bool {
    value.is_nan()
}

/// `__stack_chk_fail`: always fails with the TS stack-protection message.
pub fn stack_chk_fail() -> Result<(), String> {
    Err("Unsupported System V guest service libc.so.6:__stack_chk_fail@GLIBC_2.4: guest stack protection failure".to_string())
}

// ---------------------------------------------------------------------------
// Stdio: `SystemVStdio` buffering model (`src/guest/runtime/system-v/stdio.ts`)
// ---------------------------------------------------------------------------

/// FILE magic (`0xfbad0000`) and flag bits used by `SystemVStdio`.
pub mod file_flags {
    /// `_IO_MAGIC` (`0xfbad0000`).
    pub const MAGIC: u32 = 0xfbad_0000;
    /// `_IO_UNBUFFERED` (`0x2`).
    pub const UNBUFFERED: u32 = 0x2;
    /// `_IO_NO_READS` (`0x4`).
    pub const NO_READS: u32 = 0x4;
    /// `_IO_NO_WRITES` (`0x8`).
    pub const NO_WRITES: u32 = 0x8;
    /// `_IO_EOF_SEEN` (`0x10`).
    pub const EOF_SEEN: u32 = 0x10;
    /// `_IO_ERR_SEEN` (`0x20`).
    pub const ERR_SEEN: u32 = 0x20;
    /// `_IO_LINE_BUF` (`0x200`).
    pub const LINE_BUF: u32 = 0x200;
    /// Base flags (`0x2080`).
    pub const BASE: u32 = 0x2080;
}

/// Spawned `SystemVStdio` FILE state for one descriptor. The TS class
/// stores bytes in guest memory; this model keeps the same buffering and
/// flag behaviour in Rust state so it is testable without the ELF runner.
#[derive(Debug)]
pub struct StdioFile {
    /// Descriptor: 0 stdin, 1 stdout, 2 stderr.
    pub descriptor: i32,
    /// `_flags` including the magic in the high bits.
    pub flags: u32,
    /// Orientation: 0 unoriented, 1 wide, -1 byte.
    pub mode: i32,
    /// Pending output bytes (TS fields 4..5).
    pub out: Vec<u8>,
    /// Input buffer (TS fields 7/8/3/2).
    pub input: Vec<u8>,
    /// Read position inside `input` (TS field 1).
    pub read_pos: usize,
}

impl StdioFile {
    /// `create(descriptor, chain)`: `flags = MAGIC | BASE | (fd==0?8:4) |
    /// (fd==2?2:0)`.
    pub fn new(descriptor: i32) -> Self {
        let mut flags = file_flags::MAGIC | file_flags::BASE;
        flags |= if descriptor == 0 { file_flags::NO_WRITES } else { file_flags::NO_READS };
        if descriptor == 2 {
            flags |= file_flags::UNBUFFERED;
        }
        Self {
            descriptor,
            flags,
            mode: 0,
            out: Vec::new(),
            input: Vec::new(),
            read_pos: 0,
        }
    }

    /// `descriptor(file)`: validates the magic, then returns the fd.
    pub fn descriptor(&self) -> Result<i32, String> {
        if self.flags & 0xffff_0000 != file_flags::MAGIC {
            return Err("Invalid guest FILE magic".to_string());
        }
        Ok(self.descriptor)
    }

    /// `orient(file, wide)`: orient on first use, require a match after.
    pub fn orient(&mut self, wide: bool) -> bool {
        let desired = if wide { 1 } else { -1 };
        if self.mode == 0 {
            self.mode = desired;
        }
        self.mode == 0 || self.mode == desired
    }

    /// `error(file, errno)`: flag the file and return `-1`.
    pub fn mark_error(&mut self) -> i32 {
        self.flags |= file_flags::ERR_SEEN;
        -1
    }

    /// `error(file, errno)` convenience (errno recorded by the caller).
    pub fn error(&mut self, _errno: i32) -> i32 {
        self.mark_error()
    }
}

/// Standard-stream names for capability callbacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StdStream {
    Stdout,
    Stderr,
}

impl StdStream {
    /// TS capability key.
    pub fn name(self) -> &'static str {
        match self {
            StdStream::Stdout => "stdout",
            StdStream::Stderr => "stderr",
        }
    }
}

/// `SystemVStdio` capabilities (`SystemVCapabilities` stdio surface).
pub struct StdioCapabilities {
    /// `standardInput(maximum)`: next input bytes (empty = EOF).
    pub standard_input: Option<Box<dyn FnMut(usize) -> Vec<u8>>>,
    /// `standardOutput(stream, bytes)`: bytes written (0/invalid = error).
    pub standard_output: Option<Box<dyn FnMut(StdStream, &[u8]) -> usize>>,
    /// `standardFlush(stream)`: 0 ok, non-zero error.
    pub standard_flush: Option<Box<dyn FnMut(StdStream) -> i32>>,
    /// `outputIsTerminal` (stdout line buffering).
    pub output_is_terminal: bool,
}

impl StdioCapabilities {
    /// No capabilities (every input/output fails with the TS
    /// "no standard ... capability supplied" error).
    pub fn none() -> Self {
        Self {
            standard_input: None,
            standard_output: None,
            standard_flush: None,
            output_is_terminal: false,
        }
    }
}

/// `SystemVStdio`: stdin/stdout/stderr buffering, mirroring the TS class
/// (`create`, `outputBuffer`, `flush`, `putByte`, `put`, `write`, `get`,
/// `unget`, `fwide`, `fwrite` / `fread` counts).
pub struct SystemVStdio {
    pub stdin: StdioFile,
    pub stdout: StdioFile,
    pub stderr: StdioFile,
    pub capabilities: StdioCapabilities,
}

impl SystemVStdio {
    /// Spawn the three standard files.
    pub fn new(mut capabilities: StdioCapabilities) -> Self {
        let mut stdout = StdioFile::new(1);
        if capabilities.output_is_terminal {
            stdout.flags |= file_flags::LINE_BUF;
        }
        Self {
            stdin: StdioFile::new(0),
            stdout,
            stderr: StdioFile::new(2),
            capabilities,
        }
    }

    /// Select a file by descriptor.
    pub fn file(&mut self, descriptor: i32) -> Result<&mut StdioFile, String> {
        let file = match descriptor {
            0 => &mut self.stdin,
            1 => &mut self.stdout,
            2 => &mut self.stderr,
            _ => return Err("Invalid guest FILE magic".to_string()),
        };
        file.descriptor()?;
        Ok(file)
    }

    fn file_mut(&mut self, descriptor: i32) -> Option<&mut StdioFile> {
        match descriptor {
            0 => Some(&mut self.stdin),
            1 => Some(&mut self.stdout),
            2 => Some(&mut self.stderr),
            _ => None,
        }
    }

    /// `flush(file)`: drain the output buffer through `standardOutput` and
    /// `standardFlush`. Stdin is a no-op; other descriptors are `EBADF`.
    pub fn flush(&mut self, descriptor: i32) -> i32 {
        if descriptor == 0 {
            return 0;
        }
        if descriptor != 1 && descriptor != 2 {
            return -1;
        }
        let stream = if descriptor == 1 { StdStream::Stdout } else { StdStream::Stderr };
        let (file, caps) = if descriptor == 1 {
            (&mut self.stdout, &mut self.capabilities)
        } else {
            (&mut self.stderr, &mut self.capabilities)
        };
        if file.descriptor().is_err() {
            return -1;
        }
        flush_file(file, caps, stream)
    }

    /// `putByte`: append through the 8192-byte buffer, flushing when full or
    /// when the file is unbuffered / line-buffered on a newline.
    pub fn put_byte(&mut self, descriptor: i32, value: u8) -> i32 {
        let Some(stream) = stream_for(descriptor) else {
            return -1;
        };
        let (file, caps) = if descriptor == 1 {
            (&mut self.stdout, &mut self.capabilities)
        } else {
            (&mut self.stderr, &mut self.capabilities)
        };
        if file.descriptor().is_err() {
            return -1;
        }
        put_byte_file(file, caps, stream, value)
    }

    /// `put(file, value, wide)`: orient, reject wide `> 127`, then `putByte`.
    pub fn put(&mut self, descriptor: i32, value: i32, wide: bool) -> i32 {
        let Some(stream) = stream_for(descriptor) else {
            return -1;
        };
        if descriptor != 1 && descriptor != 2 {
            return -1;
        }
        let (file, caps) = if descriptor == 1 {
            (&mut self.stdout, &mut self.capabilities)
        } else {
            (&mut self.stderr, &mut self.capabilities)
        };
        if file.descriptor().is_err() {
            return -1;
        }
        if !file.orient(wide) {
            return -1;
        }
        if wide && (value < 0 || value > 127) {
            return file.mark_error();
        }
        put_byte_file(file, caps, stream, (value & 255) as u8)
    }

    /// `write(file, bytes)`: byte-oriented bulk write; returns bytes written.
    pub fn write(&mut self, descriptor: i32, bytes: &[u8]) -> usize {
        let Some(stream) = stream_for(descriptor) else {
            return 0;
        };
        if descriptor != 1 && descriptor != 2 {
            return 0;
        }
        {
            let file = if descriptor == 1 { &mut self.stdout } else { &mut self.stderr };
            if file.descriptor().is_err() {
                return 0;
            }
            if !file.orient(false) {
                return 0;
            }
        }
        let mut written = 0;
        for byte in bytes {
            let (file, caps) = if descriptor == 1 {
                (&mut self.stdout, &mut self.capabilities)
            } else {
                (&mut self.stderr, &mut self.capabilities)
            };
            if put_byte_file(file, caps, stream, *byte) < 0 {
                break;
            }
            written += 1;
        }
        written
    }

    /// `get(file, wide)`: refill from `standardInput(8192)` when empty.
    pub fn get(&mut self, descriptor: i32, wide: bool) -> i32 {
        if descriptor != 0 {
            return -1;
        }
        let (file, caps) = (&mut self.stdin, &mut self.capabilities);
        if file.descriptor().is_err() {
            return -1;
        }
        get_file(file, caps, wide)
    }

    /// `unget(file, value)`: step the read pointer back one byte.
    pub fn unget(&mut self, descriptor: i32, value: i32, wide: bool) -> i32 {
        if value == -1 || value == 0xffff_ffffu32 as i32 {
            return -1;
        }
        let file = match self.file_mut(descriptor) {
            Some(file) => file,
            None => return -1,
        };
        if file.descriptor().is_err() {
            return -1;
        }
        if !file.orient(wide) {
            return -1;
        }
        if file.read_pos == 0 {
            return -1;
        }
        file.read_pos -= 1;
        file.input[file.read_pos] = (value & 255) as u8;
        file.flags &= !file_flags::EOF_SEEN;
        value
    }

    /// `fwide`: orient on first use (`sign(mode)`); return the mode.
    pub fn fwide(&mut self, descriptor: i32, mode: i32) -> i32 {
        let file = match self.file_mut(descriptor) {
            Some(file) => file,
            None => return 0,
        };
        if file.mode == 0 {
            file.mode = mode.signum();
        }
        file.mode
    }

    /// `fwrite` element count: `floor(written / size)` (size 0 = 0).
    pub fn fwrite(&mut self, descriptor: i32, bytes: &[u8], size: usize) -> usize {
        if size == 0 {
            return 0;
        }
        let written = self.write(descriptor, bytes);
        written / size
    }

    /// `fread` element count: `floor(read / size)` (size 0 = 0).
    pub fn fread(&mut self, descriptor: i32, destination: &mut [u8], size: usize) -> usize {
        if size == 0 || destination.is_empty() {
            return 0;
        }
        let mut read = 0;
        while read < destination.len() {
            let value = self.get(descriptor, false);
            if value < 0 {
                break;
            }
            destination[read] = value as u8;
            read += 1;
        }
        read / size
    }
}

fn stream_for(descriptor: i32) -> Option<StdStream> {
    match descriptor {
        1 => Some(StdStream::Stdout),
        2 => Some(StdStream::Stderr),
        _ => None,
    }
}

fn flush_file(file: &mut StdioFile, caps: &mut StdioCapabilities, stream: StdStream) -> i32 {
    if !file.out.is_empty() {
        if caps.standard_output.is_none() {
            return file.mark_error();
        }
        let bytes = std::mem::take(&mut file.out);
        let mut written = 0;
        while written < bytes.len() {
            let Some(output) = caps.standard_output.as_mut() else {
                file.out.extend_from_slice(&bytes[written..]);
                return file.mark_error();
            };
            let count = output(stream, &bytes[written..]);
            if count == 0 || count > bytes.len() - written {
                file.out.extend_from_slice(&bytes[written..]);
                return file.mark_error();
            }
            written += count;
        }
    }
    if let Some(flush) = caps.standard_flush.as_mut() {
        if flush(stream) != 0 {
            return file.mark_error();
        }
    }
    0
}

fn put_byte_file(
    file: &mut StdioFile,
    caps: &mut StdioCapabilities,
    stream: StdStream,
    value: u8,
) -> i32 {
    if file.flags & file_flags::NO_WRITES != 0 {
        return file.mark_error();
    }
    if file.out.len() >= STDIO_BUFFER_BYTES {
        if flush_file(file, caps, stream) != 0 {
            return -1;
        }
    }
    file.out.push(value);
    let unbuffered = file.flags & file_flags::UNBUFFERED != 0;
    let line_buffered = file.flags & file_flags::LINE_BUF != 0 && value == b'\n';
    if unbuffered || line_buffered {
        if flush_file(file, caps, stream) != 0 {
            return -1;
        }
    }
    value as i32
}

fn get_file(file: &mut StdioFile, caps: &mut StdioCapabilities, wide: bool) -> i32 {
    if file.descriptor != 0 || file.flags & file_flags::NO_READS != 0 {
        return file.mark_error();
    }
    if !file.orient(wide) {
        return -1;
    }
    if file.read_pos >= file.input.len() {
        let Some(input) = caps.standard_input.as_mut() else {
            return -1;
        };
        let bytes = input(STDIO_BUFFER_BYTES);
        if bytes.len() > STDIO_BUFFER_BYTES {
            return -1;
        }
        if bytes.is_empty() {
            file.flags |= file_flags::EOF_SEEN;
            return -1;
        }
        file.input = bytes;
        file.read_pos = 0;
    }
    let byte = file.input[file.read_pos];
    file.read_pos += 1;
    if wide && byte > 127 {
        return file.mark_error();
    }
    byte as i32
}

// ---------------------------------------------------------------------------
// C locale ctype (`src/guest/runtime/system-v/locale.ts`: `mask`,
// `__ctype_*_loc` tables, ctype virtual methods)
// ---------------------------------------------------------------------------

/// `mask` in `locale.ts`: `__ctype_b` classification bits for one byte.
pub fn ctype_mask(value: i32) -> u16 {
    let upper = (65..=90).contains(&value);
    let lower = (97..=122).contains(&value);
    let digit = (48..=57).contains(&value);
    let print = (32..127).contains(&value);
    let graph = value > 32 && value < 127;
    let blank = value == 32 || value == 9;
    let space = value == 32 || (9..=13).contains(&value);
    let mut mask: u16 = 0;
    if upper {
        mask |= 0x100;
    }
    if lower {
        mask |= 0x200;
    }
    if upper || lower {
        mask |= 0x400;
    }
    if digit {
        mask |= 0x800;
    }
    if digit || (65..=70).contains(&value) || (97..=102).contains(&value) {
        mask |= 0x1000;
    }
    if space {
        mask |= 0x2000;
    }
    if print {
        mask |= 0x4000;
    }
    if graph {
        mask |= 0x8000;
    }
    if blank {
        mask |= 1;
    }
    if (0..32).contains(&value) || value == 127 {
        mask |= 2;
    }
    if graph && !upper && !lower && !digit {
        mask |= 4;
    }
    if upper || lower || digit {
        mask |= 8;
    }
    mask
}

/// Case-fold helper inputs: `c < 0 && c != -1` maps to `c + 256`.
fn locale_byte(c: i32) -> i32 {
    if c < 0 && c != -1 {
        c + 256
    } else {
        c
    }
}

/// `__ctype_tolower_loc` entry for `c` (sign-extended byte).
pub fn ctype_tolower(c: i32) -> i32 {
    let byte = locale_byte(c);
    if (65..=90).contains(&byte) {
        byte + 32
    } else {
        byte
    }
}

/// `__ctype_toupper_loc` entry for `c`.
pub fn ctype_toupper(c: i32) -> i32 {
    let byte = locale_byte(c);
    if (97..=122).contains(&byte) {
        byte - 32
    } else {
        byte
    }
}

/// Narrow `is`: `(mask & requested) != 0`.
pub fn ctype_is_narrow(requested: u16, c: i32) -> bool {
    ctype_mask(locale_byte(c)) & requested != 0
}

/// Wide `is` (`St5ctypeIwE`): same bits except the blank bit has no
/// three-level table (GCC 4.8 skips `bit 8` in `locale.ts`), so a request
/// for the blank bit alone never matches.
pub fn ctype_is_wide(requested: u16, c: i32) -> bool {
    ctype_mask(locale_byte(c)) & requested & !1 != 0
}

/// `widen` for the narrow facet: sign-extended byte.
pub fn ctype_widen_narrow(c: i32) -> i32 {
    ((c & 255) << 24) >> 24
}

/// `widen` for the wide facet: `0..127` identity, `128..255` map to
/// `0xffffffff`, matching the facet construction in `locale.ts`.
pub fn ctype_widen_wide(c: u8) -> u32 {
    if c < 128 {
        c as u32
    } else {
        0xffff_ffff
    }
}

/// `narrow` for the wide facet: `< 128` uses the identity narrow table,
/// `> 127` returns `default_c` (sign-extended).
pub fn ctype_narrow(value: u32, default_c: i32) -> i32 {
    if value > 127 {
        default_c
    } else {
        (value as i32) << 24 >> 24
    }
}

/// `narrow` for the narrow facet: identity (sign-extended).
pub fn ctype_narrow_identity(value: i32) -> i32 {
    ((value & 255) << 24) >> 24
}

/// Full `__ctype_b` classification table for `c` in `-128..256`
/// (index `c + 128`).
pub fn ctype_classification_table() -> [u16; 384] {
    let mut table = [0u16; 384];
    for (index, slot) in table.iter_mut().enumerate() {
        let c = index as i32 - 128;
        *slot = ctype_mask(locale_byte(c));
    }
    table
}

/// Full `__ctype_tolower` table for `c` in `-128..256`.
pub fn ctype_tolower_table() -> [i32; 384] {
    let mut table = [0i32; 384];
    for (index, slot) in table.iter_mut().enumerate() {
        let c = index as i32 - 128;
        *slot = ctype_tolower(c);
    }
    table
}

/// Full `__ctype_toupper` table for `c` in `-128..256`.
pub fn ctype_toupper_table() -> [i32; 384] {
    let mut table = [0i32; 384];
    for (index, slot) in table.iter_mut().enumerate() {
        let c = index as i32 - 128;
        *slot = ctype_toupper(c);
    }
    table
}

/// `toupper` / `tolower` range conversion over a byte slice.
pub fn ctype_convert_range(bytes: &mut [u8], upper: bool) {
    for slot in bytes.iter_mut() {
        *slot = if upper {
            ctype_toupper(*slot as i32) as u8
        } else {
            ctype_tolower(*slot as i32) as u8
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::execution::{GuestAddress, GuestCallValue};

    fn cstr(memory: &mut Vec<u8>, text: &[u8]) -> usize {
        let base = memory.len();
        memory.extend_from_slice(text);
        memory.push(0);
        base
    }

    #[test]
    fn heap_alloc_free_realloc() {
        let mut heap = SystemVHeap::new();
        let a = heap.malloc(4).unwrap();
        assert_eq!(heap.allocation_size(a), Some(4));
        heap.memory_mut()[a..a + 2].copy_from_slice(&[7, 8]);
        let b = heap.realloc(Some(a), 8).unwrap().unwrap();
        assert_eq!(&heap.memory()[b..b + 2], &[7, 8]);
        assert!(heap.realloc(Some(999), 4).is_err());
        assert!(heap.free(Some(999)).is_err());
        heap.free(None).unwrap();
        let freed = heap.realloc(Some(b), 0).unwrap();
        assert_eq!(freed, None);
    }

    #[test]
    fn heap_calloc_enomem() {
        let mut heap = SystemVHeap::new();
        assert!(heap.calloc(4, 4).is_some());
        heap.errno = 0;
        assert_eq!(heap.calloc(0x1000_0001, 0x1000_0001), None);
        assert_eq!(heap.errno, sys_err::ENOMEM);
    }

    #[test]
    fn memory_copy_set_cmp() {
        let mut memory = vec![1u8, 2, 3, 4, 5, 6];
        libc_mem_copy(&mut memory, Some(1), Some(0), 3).unwrap();
        assert_eq!(&memory[..4], &[1, 1, 2, 3]);
        libc_mem_set(&mut memory, Some(0), 9, 2).unwrap();
        assert_eq!(&memory[..2], &[9, 9]);
        // TS memcmp returns the unsigned-byte difference (libc.ts:102): 9 - 2.
        assert_eq!(libc_mem_cmp(&memory, 0, 2, 2).unwrap(), 7);
        assert_eq!(libc_mem_cmp(&memory, 0, 0, 0).unwrap(), 0);
    }

    #[test]
    fn checked_copy_overflow() {
        let mut memory = vec![0u8; 8];
        assert!(libc_mem_copy_checked(&mut memory, "__memcpy_chk", Some(0), Some(1), 4, 2).is_err());
        libc_mem_copy_checked(&mut memory, "__memcpy_chk", Some(0), Some(1), 2, 2).unwrap();
        assert_eq!(libc_mem_copy(&mut memory, None, None, 0).unwrap(), None);
    }

    #[test]
    fn string_compare_and_length() {
        let mut memory = Vec::new();
        let a = cstr(&mut memory, b"abc");
        let b = cstr(&mut memory, b"abd");
        let c = cstr(&mut memory, b"abc");
        let d = cstr(&mut memory, b"ab");
        assert_eq!(libc_string_length(&memory, a).unwrap(), 3);
        assert_eq!(libc_str_cmp(&memory, a, b).unwrap(), b'c' as i32 - b'd' as i32);
        assert_eq!(libc_str_cmp(&memory, a, c).unwrap(), 0);
        assert_eq!(libc_str_cmp(&memory, a, d).unwrap(), b'c' as i32);
        assert_eq!(libc_str_cmp(&memory, d, a).unwrap(), -(b'c' as i32));
    }

    #[test]
    fn string_copy_concat_ncopy() {
        let mut memory = Vec::new();
        let dest = cstr(&mut memory, b"ab");
        let src = cstr(&mut memory, b"cd");
        assert_eq!(libc_str_copy(&mut memory, "strcat", dest, src, true, false, None).unwrap(), dest);
        assert_eq!(read_cstr(&memory, dest).unwrap(), b"abcd");
        let dest2 = cstr(&mut memory, b"xy");
        // strcat above overwrote src in place (adjacent buffers leave it "d"),
        // so stpcpy returns dest2 + 1, matching TS (libc.ts:124-128).
        assert_eq!(libc_str_copy(&mut memory, "stpcpy", dest2, src, false, true, None).unwrap(), dest2 + 1);
        let short = cstr(&mut memory, b"z");
        assert!(libc_str_copy(&mut memory, "__strcpy_chk", short, src, false, false, Some(1)).is_err());
        let mut pad = vec![0xffu8; 5];
        let from = cstr(&mut pad, b"hi");
        libc_str_ncopy(&mut pad, Some(0), from, 5).unwrap();
        assert_eq!(&pad[..5], &[b'h', b'i', 0, 0, 0][..]);
    }

    #[test]
    fn string_search_and_tok() {
        let mut memory = Vec::new();
        let hay = cstr(&mut memory, b"hello");
        let needle = cstr(&mut memory, b"ll");
        assert_eq!(libc_str_str(&memory, hay, needle).unwrap(), Some(hay + 2));
        assert_eq!(libc_str_chr(&memory, hay, b'l', false).unwrap(), Some(hay + 2));
        assert_eq!(libc_str_chr(&memory, hay, b'l', true).unwrap(), Some(hay + 3));
        assert_eq!(libc_str_chr(&memory, hay, 0, false).unwrap(), Some(hay + 5));
        let set = cstr(&mut memory, b"ab");
        assert_eq!(libc_str_pbrk(&memory, hay, set).unwrap(), None);
        let mut text = Vec::new();
        let base = cstr(&mut text, b"a,b,,c");
        let delim = cstr(&mut text, b",");
        let mut cursor: StrtokCursor = None;
        assert_eq!(libc_str_tok(&mut text, Some(base), delim, &mut cursor).unwrap(), Some(base));
        assert_eq!(libc_str_tok(&mut text, None, delim, &mut cursor).unwrap(), Some(base + 2));
        assert_eq!(libc_str_tok(&mut text, None, delim, &mut cursor).unwrap(), Some(base + 5));
        assert_eq!(libc_str_tok(&mut text, None, delim, &mut cursor).unwrap(), None);
    }

    #[test]
    fn strtol_parses_and_clamps() {
        let mut memory = Vec::new();
        let hex = cstr(&mut memory, b"  -0x10!");
        let result = libc_str_tol(&memory, hex, 0, 8).unwrap();
        assert_eq!(result.value, -16);
        assert_eq!(result.end, 7);
        assert_eq!(result.errno, None);
        let oct = cstr(&mut memory, b"010");
        assert_eq!(libc_str_tol(&memory, oct, 0, 8).unwrap().value, 8);
        let bad = cstr(&mut memory, b"42");
        let invalid = libc_str_tol(&memory, bad, 1, 8).unwrap();
        assert_eq!(invalid.value, 0);
        assert_eq!(invalid.errno, Some(sys_err::EINVAL));
        let huge = cstr(&mut memory, b"99999999999999999999");
        let clamped = libc_str_tol(&memory, huge, 10, 8).unwrap();
        assert_eq!(clamped.value, i64::MAX);
        assert_eq!(clamped.errno, Some(sys_err::ERANGE));
        let neg = cstr(&mut memory, b"-99999999999999999999");
        assert_eq!(libc_str_tol(&memory, neg, 10, 8).unwrap().value, i64::MIN);
    }

    #[test]
    fn time_and_qsort() {
        let mut memory = vec![0u8; 8];
        assert_eq!(libc_time(Some(123), Some(0), &mut memory, 8).unwrap(), 123);
        assert_eq!(&memory[..8], &123i64.to_le_bytes()[..]);
        assert!(libc_time(None, None, &mut memory, 8).is_err());
        let mut data = Vec::new();
        for value in [9i32, -3, 9, 0, 2] {
            data.extend_from_slice(&value.to_le_bytes());
        }
        libc_qsort(
            &mut data,
            0,
            5,
            4,
            &|a, b| {
                let av = i32::from_le_bytes([a[0], a[1], a[2], a[3]]);
                let bv = i32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                av - bv
            },
        )
        .unwrap();
        let mut values = Vec::new();
        for chunk in data.chunks_exact(4) {
            values.push(i32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
        }
        assert_eq!(values, vec![-3, 0, 2, 9, 9]);
    }

    #[test]
    fn libm_operations() {
        assert_eq!(libm_apply(LibmOp::Sqrt, 9.0), 3.0);
        assert_eq!(libm_apply(LibmOp::Fabs, -2.5), 2.5);
        assert_eq!(libm_apply(LibmOp::Floor, 1.7), 1.0);
        assert_eq!(libm_apply(LibmOp::Ceil, -1.7), -1.0);
        assert_eq!(libm_apply_f32(LibmOp::Sqrt, 9.0), 3.0f32);
        assert!((libm_atan2(1.0, 1.0) - libm_atan2(1.0, 1.0).abs()).abs() < 1e-12);
        let (sin, cos) = libm_sincos(0.0);
        assert_eq!((sin, cos), (0.0, 1.0));
        assert!(libm_isnan(f64::NAN));
        assert!(!libm_isnan(1.0));
        assert!(stack_chk_fail().is_err());
    }

    #[test]
    fn stdio_roundtrip() {
        // Input feeds once, then EOF: TS get refills and returns -1 once the
        // capability yields no bytes (stdio.ts:291-299).
        let mut fed = false;
        let caps = StdioCapabilities {
            standard_input: Some(Box::new(move |_| {
                if fed { Vec::new() } else { fed = true; vec![b'h', b'i'] }
            })),
            standard_output: Some(Box::new(|stream, bytes| {
                assert_eq!(stream.name(), "stdout");
                bytes.len()
            })),
            standard_flush: None,
            output_is_terminal: false,
        };
        let mut stdio = SystemVStdio::new(caps);
        assert_eq!(stdio.put_byte(1, b'A'), b'A' as i32);
        assert_eq!(stdio.flush(1), 0);
        assert_eq!(stdio.get(0, false), b'h' as i32);
        assert_eq!(stdio.get(0, false), b'i' as i32);
        assert_eq!(stdio.get(0, false), -1);
        assert_eq!(stdio.fwide(0, -1), -1);
        assert_eq!(stdio.put(0, b'x' as i32, false), -1);
    }

    #[test]
    fn stdio_unget_and_wide_reject() {
        let mut stdio = SystemVStdio::new(StdioCapabilities {
            standard_input: Some(Box::new(|_| vec![b'a', b'b'])),
            standard_output: Some(Box::new(|_, bytes| bytes.len())),
            standard_flush: None,
            output_is_terminal: false,
        });
        assert_eq!(stdio.get(0, false), b'a' as i32);
        assert_eq!(stdio.unget(0, b'a' as i32, false), b'a' as i32);
        assert_eq!(stdio.get(0, false), b'a' as i32);
        assert_eq!(stdio.get(0, true), -1);
        assert_eq!(stdio.put(1, 200, true), -1);
        // Empty flush still runs the flush capability (none -> 0); a
        // buffered byte without `standardOutput` is the `EIO` error.
        let mut empty = SystemVStdio::new(StdioCapabilities::none());
        assert_eq!(empty.flush(1), 0);
        assert_eq!(empty.put_byte(1, b'x'), b'x' as i32);
        assert_eq!(empty.flush(1), -1);
        assert_eq!(empty.flush(0), 0);
    }

    #[test]
    fn locale_classification() {
        assert_eq!(ctype_mask(b'A' as i32), 0x100 | 0x400 | 0x1000 | 0x4000 | 0x8000 | 8);
        assert_eq!(ctype_mask(b'5' as i32), 0x800 | 0x1000 | 0x4000 | 0x8000 | 8);
        assert_eq!(ctype_mask(-1), 0);
        assert_eq!(ctype_tolower(b'A' as i32), b'a' as i32);
        assert_eq!(ctype_toupper(b'z' as i32), b'Z' as i32);
        assert!(ctype_is_narrow(1, b' ' as i32));
        // Wide blank bit has no table (locale.ts skips bit 8).
        assert!(!ctype_is_wide(1, b' ' as i32));
        assert!(ctype_is_wide(0x2000, b' ' as i32));
        assert_eq!(ctype_widen_wide(200), 0xffff_ffff);
        assert_eq!(ctype_narrow(200, 63), 63);
        let mut bytes = *b"AbC";
        ctype_convert_range(&mut bytes, true);
        assert_eq!(bytes, *b"ABC");
        let table = ctype_classification_table();
        assert_eq!(table[(b'A' as usize) + 128], ctype_mask(b'A' as i32));
        assert_eq!(system_v_file_layout(8).descriptor, 112);
        assert_eq!(system_v_file_layout(4).descriptor, 56);
        assert_eq!(libc_version_base(4), "GLIBC_2.0");
        assert_eq!(libc_version_base(8), "GLIBC_2.2.5");
    }

    #[test]
    fn guest_call_value_extraction() {
        let address = GuestAddress {
            address_space: "test".to_string(),
            byte_offset: 16,
        };
        let args = [
            GuestCallValue::Int32(-5),
            GuestCallValue::Uint64(7),
            GuestCallValue::Pointer(Some(address)),
            GuestCallValue::Pointer(None),
            GuestCallValue::Float64(2.5),
        ];
        assert_eq!(libc_integer(&args, 0).unwrap(), -5);
        assert_eq!(libc_count(&args, 1).unwrap(), 7);
        assert_eq!(libc_required_pointer(&args, 2).unwrap(), 16);
        assert_eq!(libc_pointer_offset(&args, 3).unwrap(), None);
        assert_eq!(libc_floating(&args, 4).unwrap(), 2.5);
        assert!(libc_integer(&args, 2).is_err());
        let mut memory = vec![0u8; 32];
        assert_eq!(offset_index(&memory, 16).unwrap(), 16);
        assert!(offset_index(&memory, 64).is_err());
        memory[16] = 7;
        assert_eq!(memory[16], 7);
    }
}
