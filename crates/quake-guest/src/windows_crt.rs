// SPDX-License-Identifier: GPL-2.0-or-later
//! Windows CRT helpers.
//! Port of `ucrtQuickSort` and the `installCrt` memory / string / heap /
//! conversion / math / time surface from
//! `src/guest/runtime/windows/crt.ts`.
//!
//! Slice functions take guest byte offsets into a flat `memory` buffer,
//! matching the existing `mem_move` / `mem_set` style. `GuestCallValue`
//! arguments decode to these offsets via the System V helpers in
//! `system_v_libc` (`libc_pointer_offset` / `libc_count`), so the same
//! bodies serve the CRT import callbacks.

/// `memcpy`/`memmove` byte move (forward, overlapping-safe via temp).
pub fn mem_move(memory: &mut [u8], source: usize, destination: usize, size: usize) -> Result<(), String> {
    if source + size > memory.len() || destination + size > memory.len() {
        return Err("CRT memory move is out of range".to_string());
    }
    let mut buf = memory[source..source + size].to_vec();
    memory[destination..destination + size].copy_from_slice(&buf);
    Ok(())
}

/// `memset` fill.
pub fn mem_set(memory: &mut [u8], destination: usize, size: usize, value: u8) -> Result<(), String> {
    if destination + size > memory.len() {
        return Err("CRT memory fill is out of range".to_string());
    }
    for slot in memory.iter_mut().skip(destination).take(size) {
        *slot = value;
    }
    Ok(())
}

/// `memcmp`: first differing byte.
pub fn mem_cmp(memory: &[u8], left: usize, right: usize, size: usize) -> Result<i32, String> {
    if left + size > memory.len() || right + size > memory.len() {
        return Err("CRT memory compare is out of range".to_string());
    }
    for offset in 0..size {
        let a = memory[left + offset] as i32;
        let b = memory[right + offset] as i32;
        if a != b {
            return Ok(a - b);
        }
    }
    Ok(0)
}

/// `memchr`: find a byte or None.
pub fn mem_chr(memory: &[u8], address: usize, size: usize, needle: u8) -> Result<Option<usize>, String> {
    if address + size > memory.len() {
        return Err("CRT memory search is out of range".to_string());
    }
    for offset in 0..size {
        if memory[address + offset] == needle {
            return Ok(Some(address + offset));
        }
    }
    Ok(None)
}

/// `strlen`: NUL-terminated length.
pub fn string_length(memory: &[u8], address: usize) -> Result<usize, String> {
    let mut length = 0;
    while address + length < memory.len() {
        if memory[address + length] == 0 {
            return Ok(length);
        }
        length += 1;
    }
    Err("CRT string is not terminated".to_string())
}

/// `_Xtime_get_ticks`: milliseconds to 100ns ticks.
pub fn xtime_ticks(milliseconds: i64) -> i64 {
    milliseconds.saturating_mul(10_000)
}

/// `ucrtQuickSort` over index-based compare/swap.
pub fn ucrt_quick_sort(length: usize, compare: &dyn Fn(usize, usize) -> i32, swap: &dyn Fn(usize, usize)) {
    if length < 2 {
        return;
    }
    let mut low_stack: Vec<usize> = Vec::new();
    let mut high_stack: Vec<usize> = Vec::new();
    let mut low: usize = 0;
    let mut high: usize = length - 1;
    loop {
        let size = high - low + 1;
        if size <= 8 {
            while high > low {
                let mut max = low;
                for position in low + 1..=high {
                    if compare(position, max) > 0 {
                        max = position;
                    }
                }
                swap(max, high);
                high = high.wrapping_sub(1);
            }
        } else {
            let mut mid = low + (size >> 1);
            if compare(low, mid) > 0 {
                swap(low, mid);
            }
            if compare(low, high) > 0 {
                swap(low, high);
            }
            if compare(mid, high) > 0 {
                swap(mid, high);
            }
            let mut loguy = low;
            let mut higuy = high;
            loop {
                if mid > loguy {
                    loop {
                        loguy += 1;
                        if !(loguy < mid && compare(loguy, mid) <= 0) {
                            break;
                        }
                    }
                }
                if mid <= loguy {
                    loop {
                        loguy += 1;
                        if !(loguy <= high && compare(loguy, mid) <= 0) {
                            break;
                        }
                    }
                }
                loop {
                    higuy = higuy.wrapping_sub(1);
                    if !(higuy > mid && compare(higuy, mid) > 0) {
                        break;
                    }
                }
                if higuy < loguy {
                    break;
                }
                swap(loguy, higuy);
                if mid == higuy {
                    mid = loguy;
                }
            }
            higuy += 1;
            if mid < higuy {
                loop {
                    higuy = higuy.wrapping_sub(1);
                    if !(higuy > mid && compare(higuy, mid) == 0) {
                        break;
                    }
                }
            }
            if mid >= higuy {
                loop {
                    higuy = higuy.wrapping_sub(1);
                    if !(higuy > low && compare(higuy, mid) == 0) {
                        break;
                    }
                }
            }
            if higuy - low >= high - loguy {
                if low < higuy {
                    low_stack.push(low);
                    high_stack.push(higuy);
                }
                if loguy < high {
                    low = loguy;
                    continue;
                }
            } else {
                if loguy < high {
                    low_stack.push(loguy);
                    high_stack.push(high);
                }
                if low < higuy {
                    high = higuy;
                    continue;
                }
            }
        }
        let Some(next_low) = low_stack.pop() else {
            return;
        };
        let Some(next_high) = high_stack.pop() else {
            return;
        };
        low = next_low;
        high = next_high;
    }
}

// ---------------------------------------------------------------------------
// String core: `strlen` / `strcmp` / `strncmp` / `strchr` / `strstr`
// (`installCrt` "string" family)
// ---------------------------------------------------------------------------

/// CRT read of a NUL-terminated string (latin1 bytes).
pub fn read_cstr(memory: &[u8], address: usize) -> Result<Vec<u8>, String> {
    if address > memory.len() {
        return Err("CRT string is out of range".to_string());
    }
    let mut out = Vec::new();
    let mut index = address;
    while index < memory.len() {
        let byte = memory[index];
        if byte == 0 {
            return Ok(out);
        }
        out.push(byte);
        index += 1;
        if out.len() >= 1_048_576 {
            return Err("CRT string exceeds checked maximum".to_string());
        }
    }
    Err("CRT string is not terminated".to_string())
}

/// `stringLength` for CRT (`strlen` body).
pub fn crt_string_length(memory: &[u8], address: usize) -> Result<usize, String> {
    let mut length = 0;
    while address + length < memory.len() {
        if memory[address + length] == 0 {
            return Ok(length);
        }
        length += 1;
        if length >= 1_048_576 {
            return Err("CRT string exceeds checked maximum".to_string());
        }
    }
    Err("CRT string is not terminated".to_string())
}

/// `compare` for CRT strings (same char-code rule as `system_v_libc`).
pub fn string_compare_bytes(left: &[u8], right: &[u8]) -> i32 {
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
pub fn string_compare(memory: &[u8], left: usize, right: usize) -> Result<i32, String> {
    let a = read_cstr(memory, left)?;
    let b = read_cstr(memory, right)?;
    Ok(string_compare_bytes(&a, &b))
}

/// `strncmp`: compare at most `maximum` bytes, stopping at the NUL.
pub fn string_ncompare(
    memory: &[u8],
    left: usize,
    right: usize,
    maximum: usize,
) -> Result<i32, String> {
    for offset in 0..maximum {
        if left + offset >= memory.len() || right + offset >= memory.len() {
            return Err("CRT string compare is out of range".to_string());
        }
        let a = memory[left + offset] as i32;
        let b = memory[right + offset] as i32;
        if a != b {
            return Ok(a - b);
        }
        if a == 0 {
            return Ok(0);
        }
    }
    Ok(0)
}

/// `strchr`: search the string plus its terminator.
pub fn string_chr(
    memory: &[u8],
    address: usize,
    needle: u8,
) -> Result<Option<usize>, String> {
    let mut text = read_cstr(memory, address)?;
    text.push(0);
    Ok(text
        .iter()
        .position(|b| *b == needle)
        .map(|index| address + index))
}

/// `strstr`: substring search.
pub fn string_str(
    memory: &[u8],
    address: usize,
    needle: usize,
) -> Result<Option<usize>, String> {
    let text = read_cstr(memory, address)?;
    let needle = read_cstr(memory, needle)?;
    if needle.is_empty() {
        return Ok(Some(address));
    }
    if needle.len() > text.len() {
        return Ok(None);
    }
    Ok(text
        .windows(needle.len())
        .position(|window| window == needle.as_slice())
        .map(|index| address + index))
}

// ---------------------------------------------------------------------------
// Heap: `malloc` / `calloc` / `free` / `_callnewh` (`installCrt` "heap")
// ---------------------------------------------------------------------------

/// CRT allocation limit (`0x10000000`, shared with `host.allocate`).
pub const CRT_MAX_ALLOCATION: usize = 0x1000_0000;

/// Bump allocator mirroring the CRT `host.allocate` / `host.free` pair.
/// `calloc` past the limit returns `None` (TS returns null with no errno);
/// `free` of an unknown block is `Err` (TS throws "CRT free of invalid
/// guest allocation").
pub struct CrtHeap {
    memory: Vec<u8>,
    live: std::collections::HashMap<usize, usize>,
}

impl CrtHeap {
    /// Empty guest space.
    pub fn new() -> Self {
        Self {
            memory: Vec::new(),
            live: std::collections::HashMap::new(),
        }
    }

    /// Owned guest space.
    pub fn into_memory(self) -> Vec<u8> {
        self.memory
    }

    /// Borrow the guest space.
    pub fn memory(&self) -> &[u8] {
        &self.memory
    }

    /// Borrow the guest space mutably.
    pub fn memory_mut(&mut self) -> &mut Vec<u8> {
        &mut self.memory
    }

    /// `malloc`: `size` bytes or `None` past the limit.
    pub fn malloc(&mut self, size: usize) -> Option<usize> {
        if size > CRT_MAX_ALLOCATION {
            return None;
        }
        let actual = size.max(1);
        let base = self.memory.len();
        self.memory.resize(base + actual, 0);
        self.live.insert(base, actual);
        Some(base)
    }

    /// `calloc`: `count * size` zeroed bytes or `None` past the limit.
    pub fn calloc(&mut self, count: usize, size: usize) -> Option<usize> {
        let total = count.checked_mul(size)?;
        if total > CRT_MAX_ALLOCATION {
            return None;
        }
        self.malloc(total)
    }

    /// `free`: `None` is a no-op success; unknown blocks are `Err`.
    pub fn free(&mut self, address: Option<usize>) -> Result<(), String> {
        let Some(address) = address else {
            return Ok(());
        };
        if self.live.remove(&address).is_none() {
            return Err("CRT free of invalid guest allocation".to_string());
        }
        Ok(())
    }

    /// `_callnewh`: always succeeds (0 = "allocation will be retried").
    pub fn callnewh() -> i32 {
        0
    }
}

impl Default for CrtHeap {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Conversions: `strtoul` / `atoi` / `atoll` / `atof` (`installCrt`
// "convert" family, `installWindowsFormat` errno slot)
// ---------------------------------------------------------------------------

/// `strtoul` result: value, end offset relative to the source, and errno
/// (`Some(22)` / `Some(34)` on failure, else `None`).
pub struct StrtoulResult {
    pub value: u32,
    pub end: usize,
    pub errno: Option<i32>,
}

pub mod crt_err {
    /// `EINVAL` (invalid base).
    pub const EINVAL: i32 = 22;
    /// `ERANGE` (overflow).
    pub const ERANGE: i32 = 34;
}

/// `strtoul` core over the NUL-terminated string at `source`.
pub fn crt_strtoul(
    memory: &[u8],
    source: usize,
    base: i32,
) -> Result<StrtoulResult, String> {
    let text = read_cstr(memory, source)?;
    if base != 0 && (base < 2 || base > 36) {
        return Ok(StrtoulResult {
            value: 0,
            end: 0,
            errno: Some(crt_err::EINVAL),
        });
    }
    let mut base = base;
    let mut index = 0;
    let is_space = |b: u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0c | 0x0b);
    while index < text.len() && is_space(text[index]) {
        index += 1;
    }
    let negative = index < text.len() && text[index] == b'-';
    if negative || (index < text.len() && text[index] == b'+') {
        index += 1;
    }
    let digit = |at: usize| -> i32 {
        let Some(&byte) = text.get(at) else {
            return 99;
        };
        match byte {
            b'0'..=b'9' => (byte - b'0') as i32,
            b'A'..=b'Z' => (byte - b'A') as i32 + 10,
            b'a'..=b'z' => (byte - b'a') as i32 + 10,
            _ => 99,
        }
    };
    if (base == 0 || base == 16)
        && text.get(index).copied() == Some(b'0')
        && matches!(text.get(index + 1).copied(), Some(b'x') | Some(b'X'))
        && digit(index + 2) < 16
    {
        base = 16;
        index += 2;
    }
    if base == 0 {
        base = if text.get(index).copied() == Some(b'0') {
            8
        } else {
            10
        };
    }
    let first = index;
    let mut value: u64 = 0;
    let mut overflowed = false;
    while index < text.len() && digit(index) < base {
        value = value * base as u64 + digit(index) as u64;
        if value > 0xffff_ffff {
            overflowed = true;
            value = 0xffff_ffff;
        }
        index += 1;
    }
    if index == first {
        return Ok(StrtoulResult {
            value: 0,
            end: 0,
            errno: None,
        });
    }
    if overflowed {
        return Ok(StrtoulResult {
            value: 0xffff_ffff,
            end: index,
            errno: Some(crt_err::ERANGE),
        });
    }
    let value = if negative {
        (0u64).wrapping_sub(value) as u64 as u32
    } else {
        value as u32
    };
    Ok(StrtoulResult {
        value,
        end: index,
        errno: None,
    })
}

/// Leading decimal integer (`/^\s*([+-]?\d+)/` body for `atoi`/`atoll`).
/// Accumulates with wrapping `u128` so arbitrarily long digit runs match
/// the TS `BigInt` + `asIntN` wrap.
pub fn crt_parse_int_prefix(text: &[u8]) -> i128 {
    let mut index = 0;
    let is_space = |b: u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0c | 0x0b);
    while index < text.len() && is_space(text[index]) {
        index += 1;
    }
    let negative = index < text.len() && text[index] == b'-';
    if negative || (index < text.len() && text[index] == b'+') {
        index += 1;
    }
    let digits_start = index;
    let mut value: u128 = 0;
    while index < text.len() && text[index].is_ascii_digit() {
        value = value.wrapping_mul(10).wrapping_add((text[index] - b'0') as u128);
        index += 1;
    }
    if index == digits_start {
        return 0;
    }
    let value = if negative {
        0u128.wrapping_sub(value)
    } else {
        value
    };
    value as i128
}

/// `atoi`: leading integer truncated to `i32`.
pub fn crt_atoi(memory: &[u8], source: usize) -> Result<i32, String> {
    let text = read_cstr(memory, source)?;
    Ok(crt_parse_int_prefix(&text) as i32)
}

/// `atoll`: leading integer truncated to `i64`.
pub fn crt_atoll(memory: &[u8], source: usize) -> Result<i64, String> {
    let text = read_cstr(memory, source)?;
    Ok(crt_parse_int_prefix(&text) as i64)
}

/// Longest `Number.parseFloat` prefix (`NaN` when there is none).
fn parse_float_prefix(decoded: &str) -> f64 {
    let text = decoded.trim_start();
    // `Infinity` / `Inf` / `NaN` (case-insensitive, optional sign).
    let lowered = text.to_ascii_lowercase();
    let (sign, rest) = if let Some(stripped) = lowered.strip_prefix('-') {
        (-1.0f64, stripped.to_string())
    } else if let Some(stripped) = lowered.strip_prefix('+') {
        (1.0f64, stripped.to_string())
    } else {
        (1.0f64, lowered.clone())
    };
    if rest.starts_with("infinity") || rest.starts_with("inf") {
        return sign * f64::INFINITY;
    }
    if rest.starts_with("nan") {
        return f64::NAN;
    }
    let bytes = text.as_bytes();
    let mut index = 0;
    if index < bytes.len() && (bytes[index] == b'+' || bytes[index] == b'-') {
        index += 1;
    }
    let mut digits = 0;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
        digits += 1;
    }
    if index < bytes.len() && bytes[index] == b'.' {
        index += 1;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return f64::NAN;
    }
    if index < bytes.len() && (bytes[index] == b'e' || bytes[index] == b'E') {
        let exponent_start = index;
        let mut next = index + 1;
        if next < bytes.len() && (bytes[next] == b'+' || bytes[next] == b'-') {
            next += 1;
        }
        let mut exponent_digits = 0;
        while next < bytes.len() && bytes[next].is_ascii_digit() {
            next += 1;
            exponent_digits += 1;
        }
        if exponent_digits > 0 {
            index = next;
        } else {
            index = exponent_start;
        }
    }
    let end = index;
    if end == 0 {
        return f64::NAN;
    }
    text[..end].parse::<f64>().unwrap_or(f64::NAN)
}

/// `atof`: `Number.parseFloat` semantics (`NaN` -> `0.0`).
pub fn crt_atof(memory: &[u8], source: usize) -> Result<f64, String> {
    let text = read_cstr(memory, source)?;
    let decoded = String::from_utf8_lossy(&text);
    let value = parse_float_prefix(&decoded);
    Ok(if value.is_nan() { 0.0 } else { value })
}

// ---------------------------------------------------------------------------
// Math: `installMath` ("math" family)
// ---------------------------------------------------------------------------

/// Binary32 unary operation (`Math.fround(Math.x)` divergence note in TS).
pub fn math_unary_f32(name: &str, value: f32) -> Result<f32, String> {
    let result = match name {
        "acosf" => value.acos(),
        "sinf" => value.sin(),
        "ceilf" => value.ceil(),
        "cosf" => value.cos(),
        "truncf" => value.trunc(),
        "log2f" => value.log2(),
        "floorf" => value.floor(),
        "sqrtf" => value.sqrt(),
        "tanf" => value.tan(),
        _ => return Err(format!("Unknown CRT math unary {name}")),
    };
    Ok(result)
}

/// Binary32 binary operation.
pub fn math_binary_f32(name: &str, a: f32, b: f32) -> Result<f32, String> {
    match name {
        "atan2f" => Ok(a.atan2(b)),
        "fmodf" => Ok(a % b),
        _ => Err(format!("Unknown CRT math binary {name}")),
    }
}

/// `pow` (binary64).
pub fn math_pow(a: f64, b: f64) -> f64 {
    a.powf(b)
}

/// `nextafterf`: single-step neighbours in binary32 bit space.
pub fn math_nextafterf(a: f32, b: f32) -> f32 {
    let a = a as f64 as f32;
    let b = b as f64 as f32;
    if a.is_nan() || b.is_nan() {
        return a + b;
    }
    if a == b {
        return b;
    }
    let mut bits = a.to_bits();
    if a == 0.0 {
        bits = if b < 0.0 { 0x8000_0001 } else { 1 };
    } else {
        // `b > a === a > 0 ? 1 : -1` (toward `b`).
        let step: u32 = if (b > a) == (a > 0.0) { 1 } else { u32::MAX };
        bits = bits.wrapping_add(step);
    }
    f32::from_bits(bits)
}

/// `modf`: `(fraction, whole)` with the TS `-0` rule.
pub fn math_modf(value: f64) -> (f64, f64) {
    let whole = value.trunc();
    let fraction = if value.is_finite() {
        value - whole
    } else if value.is_nan() {
        f64::NAN
    } else {
        0.0
    };
    let fraction = if fraction == 0.0 && (value < 0.0 || value.is_sign_negative()) {
        -0.0
    } else {
        fraction
    };
    (fraction, whole)
}

/// `_dclass` / `_fdclass` / `_dsign` shared classification.
pub fn math_dclass(value: f64, is_f32: bool) -> i32 {
    if value.is_nan() {
        return 2;
    }
    if !value.is_finite() {
        return 1;
    }
    if value == 0.0 {
        return 0;
    }
    let subnormal = if is_f32 {
        value.abs() < 2f64.powi(-126)
    } else {
        value.abs() < 2f64.powi(-1022)
    };
    if subnormal {
        -2
    } else {
        -1
    }
}

/// `_dsign`: sign bit as `0x8000` (`-32768` via the int16 slot).
pub fn math_dsign(value: f64) -> i32 {
    if value < 0.0 || value.is_sign_negative() && value == 0.0 {
        -32768
    } else {
        0
    }
}

// ---------------------------------------------------------------------------
// Onexit / initterm (`installCrt` "runtime" family)
// ---------------------------------------------------------------------------

/// Per-process onexit table (`_initialize_onexit_table` /
/// `_register_onexit_function` / `_execute_onexit_table` / `_cexit`).
#[derive(Clone, Debug, Default)]
pub struct OnexitTable {
    callbacks: Vec<usize>,
}

impl OnexitTable {
    /// Empty table.
    pub fn new() -> Self {
        Self::default()
    }

    /// `_register_onexit_function`: append a callback.
    pub fn register(&mut self, callback: usize) {
        self.callbacks.push(callback);
    }

    /// Registered callbacks in order.
    pub fn callbacks(&self) -> &[usize] {
        &self.callbacks
    }

    /// `_execute_onexit_table`: drain in LIFO order (TS invokes from the
    /// end, nulls each slot, then frees the buffer).
    pub fn execute(&mut self) -> Vec<usize> {
        let mut executed = Vec::new();
        while let Some(callback) = self.callbacks.pop() {
            executed.push(callback);
        }
        executed
    }

    /// `_cexit` empties the table.
    pub fn clear(&mut self) {
        self.callbacks.clear();
    }
}

/// `_configure_narrow_argv` mode gate (`0..=2`).
pub fn configure_narrow_argv(mode: i64) -> Result<(), String> {
    if mode < 0 || mode > 2 {
        return Err("Unsupported Windows guest import ucrtbase.dll!_configure_narrow_argv: invalid argument mode".to_string());
    }
    Ok(())
}

/// `_initterm` invocation loop: `None` (null) slots are skipped; the first
/// `Err` / non-zero result stops the loop (TS returns the result).
pub fn initterm(
    callbacks: &[Option<usize>],
    invoke: &dyn Fn(usize) -> Result<i32, String>,
) -> Result<(), String> {
    for slot in callbacks {
        let Some(target) = slot else {
            continue;
        };
        let result = invoke(*target)?;
        if result != 0 {
            return Err(format!("CRT initializer returned {result}"));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Time / locale: `_time64` / `_localtime64` / `localeconv` ("time" /
// "locale" families)
// ---------------------------------------------------------------------------

/// `tm` struct (`_localtime64` layout: 9 `i32` fields).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CrtTm {
    pub sec: i32,
    pub min: i32,
    pub hour: i32,
    pub mday: i32,
    pub mon: i32,
    pub year: i32,
    pub wday: i32,
    pub yday: i32,
    pub isdst: i32,
}

/// Days since 1970-01-01 (Howard Hinnant civil algorithm, UTC).
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = (year - era * 400) as u64;
    let mp = if month > 2 { month - 3 } else { month + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + day as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe as i64 - 719468
}

/// `_localtime64` for a seconds-since-epoch value (`None` outside
/// `0..=32535215999`). Uses UTC fields (TS uses host-local `Date`; tests
/// pin UTC cases). Month is 0-based, `year` is years since 1900.
pub fn localtime64(seconds: i64) -> Option<CrtTm> {
    if seconds < 0 || seconds > 32_535_215_999 {
        return None;
    }
    let days = seconds.div_euclid(86_400);
    let secs = seconds.rem_euclid(86_400);
    // Civil to days (Hinnant).
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    if month <= 2 {
        year += 1;
    }
    let yday = days - days_from_civil(year, 1, 1);
    let wday = (days + 4).rem_euclid(7);
    Some(CrtTm {
        sec: (secs % 60) as i32,
        min: ((secs / 60) % 60) as i32,
        hour: (secs / 3600) as i32,
        mday: day as i32,
        mon: (month - 1) as i32,
        year: (year - 1900) as i32,
        wday: wday as i32,
        yday: yday as i32,
        isdst: 0,
    })
}

/// `_time64` body: seconds since epoch plus an optional out-pointer store.
pub fn time64(now_milliseconds: i64, destination: Option<&mut [u8]>) -> i64 {
    let time = now_milliseconds / 1000;
    if let Some(out) = destination {
        if out.len() >= 8 {
            out[..8].copy_from_slice(&time.to_le_bytes());
        }
    }
    time
}

/// C-locale `lconv` (`localeconv` service in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct CrtLocale {
    pub decimal_point: Vec<u8>,
    pub thousands_sep: Vec<u8>,
    pub grouping: Vec<u8>,
    pub int_curr_symbol: Vec<u8>,
    pub currency_symbol: Vec<u8>,
    pub mon_decimal_point: Vec<u8>,
    pub mon_thousands_sep: Vec<u8>,
    pub mon_grouping: Vec<u8>,
    pub positive_sign: Vec<u8>,
    pub negative_sign: Vec<u8>,
    /// 14 `CHAR_MAX` (`127`) tail bytes (`lconv` char fields).
    pub char_max_tail: [u8; 14],
}

impl CrtLocale {
    /// The `C` locale (TS fills 10 pointers + 14 `0x7f` bytes).
    pub fn c_locale() -> Self {
        Self {
            decimal_point: b".".to_vec(),
            thousands_sep: Vec::new(),
            grouping: Vec::new(),
            int_curr_symbol: Vec::new(),
            currency_symbol: Vec::new(),
            mon_decimal_point: Vec::new(),
            mon_thousands_sep: Vec::new(),
            mon_grouping: Vec::new(),
            positive_sign: Vec::new(),
            negative_sign: Vec::new(),
            char_max_tail: [127; 14],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crt_memory_helpers() {
        let mut memory = vec![1u8, 2, 3, 4];
        mem_move(&mut memory, 0, 2, 2).unwrap();
        assert_eq!(memory, vec![1, 2, 1, 2]);
        mem_set(&mut memory, 0, 2, 9).unwrap();
        assert_eq!(&memory[..2], &[9, 9]);
        assert_eq!(mem_cmp(&memory, 0, 2, 2).unwrap(), 8);
        assert_eq!(mem_chr(&memory, 0, 4, 1).unwrap(), Some(2));
        assert_eq!(mem_chr(&memory, 0, 4, 7).unwrap(), None);
        let mut text = b"abc\x00".to_vec();
        assert_eq!(string_length(&text, 0).unwrap(), 3);
        text.pop();
        assert!(string_length(&text, 0).is_err());
        assert_eq!(xtime_ticks(2), 20_000);
    }

    #[test]
    fn sorts() {
        use std::cell::RefCell;
        let raw = vec![5, 1, 4, 2, 3];
        let data = RefCell::new(raw);
        let len = data.borrow().len();
        ucrt_quick_sort(
            len,
            &|a, b| data.borrow()[a] - data.borrow()[b],
            &|max, high| data.borrow_mut().swap(max, high),
        );
        assert_eq!(*data.borrow(), vec![1, 2, 3, 4, 5]);
        let data = RefCell::new(vec![9, 7, 5, 3, 1, 8, 6, 4, 2, 0]);
        let len = data.borrow().len();
        ucrt_quick_sort(
            len,
            &|a, b| data.borrow()[a] - data.borrow()[b],
            &|max, high| data.borrow_mut().swap(max, high),
        );
        assert_eq!(*data.borrow(), vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
    }

    #[test]
    fn crt_strings() {
        let mut memory = Vec::new();
        memory.extend_from_slice(b"hello\x00");
        memory.extend_from_slice(b"hellp\x00");
        assert_eq!(crt_string_length(&memory, 0).unwrap(), 5);
        assert_eq!(string_compare(&memory, 0, 6).unwrap(), b'o' as i32 - b'p' as i32);
        assert_eq!(string_ncompare(&memory, 0, 6, 4).unwrap(), 0);
        assert_eq!(string_ncompare(&memory, 0, 6, 5).unwrap(), -1);
        assert_eq!(string_chr(&memory, 0, b'l').unwrap(), Some(2));
        assert_eq!(string_chr(&memory, 0, 0).unwrap(), Some(5));
        let needle = memory.len();
        memory.extend_from_slice(b"ll\x00");
        assert_eq!(string_str(&memory, 0, needle).unwrap(), Some(2));
        assert_eq!(string_str(&memory, 0, 0).unwrap(), Some(0));
    }

    #[test]
    fn crt_heap() {
        let mut heap = CrtHeap::new();
        let a = heap.malloc(4).unwrap();
        assert_eq!(heap.calloc(2, 2), Some(a + 4));
        assert_eq!(heap.calloc(0x1000_0001, 4), None);
        assert_eq!(CrtHeap::callnewh(), 0);
        heap.free(None).unwrap();
        heap.free(Some(a)).unwrap();
        assert!(heap.free(Some(a)).is_err());
    }

    #[test]
    fn crt_conversions() {
        let mut memory = Vec::new();
        memory.extend_from_slice(b"-0x10!\x00");
        let result = crt_strtoul(&memory, 0, 0).unwrap();
        assert_eq!(result.value, 0xffff_fff0);
        assert_eq!(result.end, 5);
        assert_eq!(result.errno, None);
        let second = memory.len();
        memory.extend_from_slice(b"4294967296x\x00");
        let overflow = crt_strtoul(&memory, second, 10).unwrap();
        assert_eq!(overflow.value, 0xffff_ffff);
        assert_eq!(overflow.errno, Some(crt_err::ERANGE));
        assert_eq!(crt_strtoul(&memory, second, 1).unwrap().errno, Some(crt_err::EINVAL));
        let third = memory.len();
        memory.extend_from_slice(b"  -42abc\x00");
        assert_eq!(crt_atoi(&memory, third).unwrap(), -42);
        assert_eq!(crt_atoll(&memory, third).unwrap(), -42);
        let fourth = memory.len();
        memory.extend_from_slice(b"1.5abc\x00");
        assert_eq!(crt_atof(&memory, fourth).unwrap(), 1.5);
    }

    #[test]
    fn crt_math() {
        assert_eq!(math_unary_f32("sqrtf", 9.0).unwrap(), 3.0);
        assert_eq!(math_unary_f32("floorf", 1.7).unwrap(), 1.0);
        assert_eq!(math_binary_f32("fmodf", 5.0, 2.0).unwrap(), 1.0);
        assert_eq!(math_pow(2.0, 3.0), 8.0);
        assert_eq!(math_nextafterf(1.0, 2.0), 1.0 + 2f32.powi(-23));
        assert_eq!(math_nextafterf(0.0, -1.0), f32::from_bits(0x8000_0001));
        let (fraction, whole) = math_modf(-2.0);
        assert!(fraction.is_sign_negative() && fraction == 0.0);
        assert_eq!(whole, -2.0);
        assert_eq!(math_dclass(f64::NAN, false), 2);
        assert_eq!(math_dclass(f64::INFINITY, false), 1);
        assert_eq!(math_dclass(0.0, true), 0);
        assert_eq!(math_dclass(1.0, true), -1);
        assert_eq!(math_dclass(1e-39, true), -2);
        assert_eq!(math_dsign(-0.0), -32768);
        assert_eq!(math_dsign(1.0), 0);
        assert!(math_unary_f32("unknown", 1.0).is_err());
    }

    #[test]
    fn crt_onexit_and_init_term() {
        let mut table = OnexitTable::new();
        table.register(1);
        table.register(2);
        table.register(3);
        assert_eq!(table.execute(), vec![3, 2, 1]);
        assert!(table.callbacks().is_empty());
        table.register(9);
        table.clear();
        assert!(table.callbacks().is_empty());
        assert!(configure_narrow_argv(0).is_ok());
        assert!(configure_narrow_argv(3).is_err());
        let slots = vec![Some(1), None, Some(2)];
        let seen = std::cell::RefCell::new(Vec::new());
        initterm(&slots, &|target| {
            seen.borrow_mut().push(target);
            Ok(0)
        })
        .unwrap();
        assert_eq!(*seen.borrow(), vec![1, 2]);
        assert!(initterm(&slots, &|_| Err("boom".to_string())).is_err());
    }

    #[test]
    fn crt_time_and_locale() {
        assert_eq!(time64(1700000000123, None), 1700000000);
        let mut out = vec![0u8; 8];
        assert_eq!(time64(1000, Some(&mut out)), 1);
        assert_eq!(&out[..8], &1i64.to_le_bytes()[..]);
        // 1970-01-01 00:00:00 UTC was a Thursday (wday 4).
        let epoch = localtime64(0).unwrap();
        assert_eq!(
            epoch,
            CrtTm {
                sec: 0,
                min: 0,
                hour: 0,
                mday: 1,
                mon: 0,
                year: 70,
                wday: 4,
                yday: 0,
                isdst: 0,
            }
        );
        assert_eq!(localtime64(-1), None);
        assert_eq!(localtime64(32_535_216_000), None);
        // 2000-01-01 00:00:00 UTC was a Saturday.
        let y2k = localtime64(946684800).unwrap();
        assert_eq!((y2k.year, y2k.mon, y2k.mday, y2k.wday), (100, 0, 1, 6));
        let locale = CrtLocale::c_locale();
        assert_eq!(locale.decimal_point, b".".to_vec());
        assert!(locale.thousands_sep.is_empty());
        assert_eq!(locale.char_max_tail, [127; 14]);
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 1, 1), 10957);
    }
}
