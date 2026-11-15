// SPDX-License-Identifier: GPL-2.0-or-later
//! Windows kernel services.
//! Port of the pure helpers of `installKernel`, `installFiles` and
//! `installLocale` from `src/guest/runtime/windows/kernel.ts`.
//!
//! Guest-memory-backed services (thread stacks, TEB slots, callback
//! invocation, file capabilities) stay in `WindowsGuestRuntime`; this file
//! holds the value-level logic (code pages, handles, locks, time, file
//! offsets, string-type flags) so it is testable on slices.

/// `WindowsServiceHost` kernel subset.
#[derive(Clone, Debug)]
pub struct WindowsKernel {
    pub last_error: u32,
    pub process_id: u32,
    pub thread_id: u32,
    pointer_secret: u64,
}

impl WindowsKernel {
    pub fn new(secret: u64, process_id: u32, thread_id: u32) -> Self {
        Self {
            last_error: 0,
            process_id,
            thread_id,
            pointer_secret: secret | 1,
        }
    }

    /// `EncodePointer`/`DecodePointer`: XOR with the process secret.
    pub fn encode_pointer(&self, pointer: u64) -> u64 {
        pointer ^ self.pointer_secret
    }

    pub fn decode_pointer(&self, encoded: u64) -> u64 {
        encoded ^ self.pointer_secret
    }

    pub fn get_process_heap(&self) -> u64 {
        0x1000
    }

    pub fn set_last_error(&mut self, error: u32) {
        self.last_error = error;
    }

    pub fn get_last_error(&self) -> u32 {
        self.last_error
    }

    pub fn current_process_id(&self) -> u32 {
        self.process_id
    }

    pub fn current_thread_id(&self) -> u32 {
        self.thread_id
    }

    /// Current process handle is the invalid pseudo-handle.
    pub fn current_process(&self) -> u64 {
        u64::MAX
    }
}

// ---------------------------------------------------------------------------
// Code pages / command line / environment (`installKernel`)
// ---------------------------------------------------------------------------

/// `GetVersion` (`0x05650004`).
pub fn version() -> u32 {
    0x0565_0004
}

/// `GetACP`.
pub fn ansi_code_page() -> u32 {
    1252
}

/// `GetOEMCP`.
pub fn oem_code_page() -> u32 {
    437
}

/// `IsValidCodePage`: 1252 / 437 / 65001.
pub fn is_valid_code_page(code_page: u32) -> bool {
    [1252, 437, 65001].contains(&code_page)
}

/// `CPINFO` default character and flags (`GetCPInfo`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodePageInfo {
    pub code_page: u32,
    pub max_char_size: u32,
    pub default_char: u16,
}

/// `GetCPInfo` gate (`0 / 1 / 1252 / 437 / 65001`, else `ERROR_INVALID_PARAMETER`).
pub fn get_cp_info(code_page: u32) -> Option<CodePageInfo> {
    if ![0, 1, 1252, 437, 65001].contains(&code_page) {
        return None;
    }
    Some(CodePageInfo {
        code_page,
        max_char_size: if code_page == 65001 { 4 } else { 1 },
        default_char: 63,
    })
}

/// `GetCommandLineA` / `GetCommandLineW` default.
pub fn default_command_line() -> &'static str {
    "\"quake-typescript.exe\""
}

/// Join the environment map into an `A` / `W` environment block
/// (`KEY=VALUE\0...` plus the final terminator).
pub fn environment_block(environment: &[(String, String)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (key, value) in environment {
        out.extend_from_slice(key.as_bytes());
        out.push(b'=');
        out.extend_from_slice(value.as_bytes());
        out.push(0);
    }
    out.push(0);
    out
}

/// `GetModuleFileNameA` / `GetModuleFileNameW` truncation helper:
/// reports the full length and whether it is truncated (the caller copies
/// `min(len, size - 1)` code units; truncated -> `ERROR_INSUFFICIENT_BUFFER` = 122).
pub fn module_file_name(name: &str, size: usize, _wide: bool) -> Result<(usize, bool), u32> {
    if size == 0 {
        return Err(122);
    }
    let length = name.chars().count();
    let truncated = length >= size;
    Ok((length, truncated))
}

// ---------------------------------------------------------------------------
// Virtual memory / heap knobs (`installKernel`)
// ---------------------------------------------------------------------------

/// `VirtualAlloc` protection -> permission name (TS mapping).
pub fn virtual_protection(protection: u32) -> Option<&'static str> {
    match protection {
        1 => Some("none"),
        2 => Some("read"),
        4 => Some("read-write"),
        0x10 => Some("execute"),
        0x20 => Some("read-execute"),
        0x40 => Some("read-write-execute"),
        _ => None,
    }
}

/// `HeapAlloc` size gate shared with `host.allocate`.
pub fn heap_allocation_bytes(size: usize) -> Option<usize> {
    if size > 0x1000_0000 {
        None
    } else {
        Some(size.max(1))
    }
}

// ---------------------------------------------------------------------------
// Synchronization: critical sections / SRW locks / interlocked / SLIST
// (`installKernel`)
// ---------------------------------------------------------------------------

/// `CRITICAL_SECTION` state (lock/depth/owner/spin count).
#[derive(Clone, Copy, Debug, Default)]
pub struct CriticalSection {
    pub lock: u32,
    pub depth: u32,
    pub owner: u32,
    pub spin: u32,
}

impl CriticalSection {
    /// `InitializeCriticalSection` (+ spin-count variants).
    pub fn initialize(&mut self, spin: u32) {
        self.lock = 0xffff_ffff;
        self.depth = 0;
        self.owner = 0;
        self.spin = spin & 0x7fff_ffff;
    }

    /// `SetCriticalSectionSpinCount`: returns the previous spin count.
    pub fn set_spin_count(&mut self, spin: u32) -> u32 {
        let previous = self.spin;
        self.spin = spin & 0x7fff_ffff;
        previous
    }

    /// `EnterCriticalSection` (recursive owner, contended -> `Err`).
    pub fn enter(&mut self, thread_id: u32) -> Result<(), String> {
        if self.depth != 0 && self.owner != thread_id {
            return Err("contended lock requires a guest thread scheduler".to_string());
        }
        self.lock = self.depth;
        self.depth += 1;
        self.owner = thread_id;
        Ok(())
    }

    /// `LeaveCriticalSection` (owner-only; `Err` when unowned).
    pub fn leave(&mut self, thread_id: u32) -> Result<(), String> {
        if self.depth == 0 || self.owner != thread_id {
            return Err("Unowned guest critical section".to_string());
        }
        self.lock = self.depth.wrapping_sub(2);
        self.depth -= 1;
        if self.depth == 0 {
            self.owner = 0;
        }
        Ok(())
    }
}

/// SRW lock (`*_SRWLock*`): non-zero value means held.
#[derive(Clone, Copy, Debug, Default)]
pub struct SrwLock {
    pub value: u64,
}

impl SrwLock {
    /// `AcquireSRWLockExclusive`.
    pub fn acquire(&mut self) -> Result<(), String> {
        if self.value != 0 {
            return Err("contended lock requires a guest thread scheduler".to_string());
        }
        self.value = 1;
        Ok(())
    }

    /// `ReleaseSRWLockExclusive`.
    pub fn release(&mut self) -> Result<(), String> {
        if self.value == 0 {
            return Err("Unowned guest SRW lock".to_string());
        }
        self.value = 0;
        Ok(())
    }
}

/// `InterlockedIncrement` / `InterlockedDecrement` word update.
pub fn interlocked_step(value: i32, increment: bool) -> i32 {
    if increment {
        value.wrapping_add(1)
    } else {
        value.wrapping_sub(1)
    }
}

/// `InterlockedFlushSList` for 32-bit headers (8 bytes: next pointer +
/// sequence at offset 6).
pub fn slist_flush32(header: &mut [u8; 8]) -> Option<u32> {
    let next = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    if next == 0 {
        return None;
    }
    let sequence = u16::from_le_bytes([header[6], header[7]]);
    header.fill(0);
    header[6..8].copy_from_slice(&sequence.wrapping_add(1).to_le_bytes());
    Some(next)
}

/// `InterlockedFlushSList` for 64-bit headers (16 bytes: low 8 = next in
/// `upper & ~15`, sequence in the low 16 bits).
pub fn slist_flush64(header: &mut [u8; 16]) -> Option<u64> {
    let lower = u64::from_le_bytes(header[0..8].try_into().unwrap());
    let upper = u64::from_le_bytes(header[8..16].try_into().unwrap());
    let next = upper & !15;
    if next == 0 {
        return None;
    }
    let new_lower = (lower & !0xffff) + 0x1_0000;
    header[0..8].copy_from_slice(&new_lower.to_le_bytes());
    header[8..16].copy_from_slice(&(upper & 15).to_le_bytes());
    Some(next)
}

/// `InitializeSListHead` header bytes (8 / 16 zero bytes).
pub fn slist_head_bytes(width: usize) -> Vec<u8> {
    vec![0; if width == 4 { 8 } else { 16 }]
}

// ---------------------------------------------------------------------------
// Time helpers (`installKernel`)
// ---------------------------------------------------------------------------

/// 1601-01-01 -> 1970-01-01 offset (`116444736000000000` 100ns ticks).
pub const FILETIME_EPOCH_TICKS: i64 = 116_444_736_000_000_000;

/// `GetSystemTimeAsFileTime` value for a millisecond clock.
pub fn system_time_file_time(now_milliseconds: i64) -> i64 {
    now_milliseconds * 10_000 + FILETIME_EPOCH_TICKS
}

/// `QueryPerformanceFrequency` default.
pub fn performance_frequency() -> i64 {
    1_000_000
}

/// `IsDebuggerPresent` / `IsProcessorFeaturePresent` gates.
pub fn is_debugger_present() -> bool {
    false
}

pub fn is_processor_feature_present(feature: u32) -> bool {
    [6, 10].contains(&feature)
}

// ---------------------------------------------------------------------------
// Files (`installFiles`): offsets, types, std handles
// ---------------------------------------------------------------------------

/// Standard handle ids.
pub const STD_INPUT_ID: i32 = -10;
/// Standard handle ids.
pub const STD_OUTPUT_ID: i32 = -11;
/// Standard handle ids.
pub const STD_ERROR_ID: i32 = -12;

/// `GetFileType`: 0 unknown, 2 char device (std), 1 regular file.
pub fn file_type(is_standard: bool, known: bool) -> u32 {
    if !known {
        0
    } else if is_standard {
        2
    } else {
        1
    }
}

/// `SetFilePointer` position: `origin 0/1/2` plus a signed distance.
pub fn set_file_pointer(offset: usize, file_size: usize, origin: u32, distance: i64) -> Option<usize> {
    let base = match origin {
        0 => 0i64,
        1 => offset as i64,
        2 => file_size as i64,
        _ => return None,
    };
    let position = base + distance;
    if position < 0 || position > i64::from(u32::MAX) * 2 + 1 {
        return None;
    }
    Some(position as usize)
}

/// `CreateFileA` access decode (`GENERIC_READ` / `GENERIC_WRITE` bits).
pub fn create_file_access(access: u32) -> (bool, bool) {
    ((access & 0x8000_0000) != 0, (access & 0x4000_0000) != 0)
}

// ---------------------------------------------------------------------------
// Locale conversions (`installLocale`): string types, case mapping, code pages
// ---------------------------------------------------------------------------

/// `GetStringTypeA` / `GetStringTypeW` `CT_CTYPE1` flag word.
pub fn string_type_flags(code: u32) -> u16 {
    let ch = char::from_u32(code).unwrap_or('\u{fffd}');
    let mut flags: u16 = 0;
    if ch.is_ascii_uppercase() {
        flags |= 1;
    }
    if ch.is_ascii_lowercase() {
        flags |= 2;
    }
    if ch.is_ascii_digit() {
        flags |= 4;
    }
    if ch.is_whitespace() {
        flags |= 8;
    }
    if ch.is_ascii_punctuation() {
        flags |= 16;
    }
    if code < 32 || code == 127 {
        flags |= 32;
    }
    if ch == ' ' || ch == '\t' {
        flags |= 64;
    }
    if ch.is_ascii_hexdigit() {
        flags |= 128;
    }
    if ch.is_ascii_alphabetic() {
        flags |= 256;
    }
    flags
}

/// `LCMapString` (`0x100` lowercase, `0x200` uppercase).
pub fn lc_map_string(flags: u32, text: &str) -> Option<String> {
    match flags {
        0x100 => Some(text.to_lowercase()),
        0x200 => Some(text.to_uppercase()),
        _ => None,
    }
}

/// Windows-1252 decode table (`TextDecoder("windows-1252")` equivalence
/// for the 0x80..=0x9F range the guest uses). Bytes 0x00..=0x7F and
/// 0xA0..=0xFF are Latin-1; the C1 range is mapped explicitly.
pub fn windows1252_decode_byte(byte: u8) -> char {
    match byte {
        0x80 => '\u{20ac}',
        0x81 => '\u{81}',
        0x82 => '\u{201a}',
        0x83 => '\u{0192}',
        0x84 => '\u{201e}',
        0x85 => '\u{2026}',
        0x86 => '\u{2020}',
        0x87 => '\u{2021}',
        0x88 => '\u{02c6}',
        0x89 => '\u{2030}',
        0x8a => '\u{0160}',
        0x8b => '\u{2039}',
        0x8c => '\u{0152}',
        0x8d => '\u{8d}',
        0x8e => '\u{017d}',
        0x8f => '\u{8f}',
        0x90 => '\u{90}',
        0x91 => '\u{2018}',
        0x92 => '\u{2019}',
        0x93 => '\u{201c}',
        0x94 => '\u{201d}',
        0x95 => '\u{2022}',
        0x96 => '\u{2013}',
        0x97 => '\u{2014}',
        0x98 => '\u{02dc}',
        0x99 => '\u{2122}',
        0x9a => '\u{0161}',
        0x9b => '\u{203a}',
        0x9c => '\u{0153}',
        0x9d => '\u{9d}',
        0x9e => '\u{017e}',
        0x9f => '\u{0178}',
        _ => byte as char,
    }
}

/// Encode a scalar to Windows-1252 (`?` = 63 for unmappable characters,
/// with the `usedDefault` flag reported).
pub fn windows1252_encode_char(code: u32) -> (u8, bool) {
    if code < 256 {
        return (code as u8, false);
    }
    for byte in 0x80..=0xff {
        if windows1252_decode_byte(byte) as u32 == code {
            return (byte, false);
        }
    }
    (63, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_and_error() {
        let mut kernel = WindowsKernel::new(0x42, 123, 456);
        assert_eq!(kernel.encode_pointer(0x100), 0x143);
        assert_eq!(kernel.decode_pointer(0x143), 0x100);
        assert_eq!(kernel.get_process_heap(), 0x1000);
        kernel.set_last_error(5);
        assert_eq!(kernel.get_last_error(), 5);
        assert_eq!(kernel.current_process_id(), 123);
        assert_eq!(kernel.current_process(), u64::MAX);
    }

    #[test]
    fn code_pages_and_environment() {
        assert_eq!(version(), 0x0565_0004);
        assert!(is_valid_code_page(1252));
        assert!(!is_valid_code_page(999));
        assert_eq!(get_cp_info(65001).unwrap().max_char_size, 4);
        assert_eq!(get_cp_info(1252).unwrap().max_char_size, 1);
        assert_eq!(get_cp_info(999), None);
        assert_eq!(default_command_line(), "\"quake-typescript.exe\"");
        let block = environment_block(&[("PATH".to_string(), "/bin".to_string())]);
        assert_eq!(block, b"PATH=/bin\x00\x00".to_vec());
        let (length, truncated) = module_file_name("quake.exe", 9, false).unwrap();
        assert_eq!((length, truncated), (9, true));
        assert_eq!(module_file_name("a", 0, false), Err(122));
    }

    #[test]
    fn locks_and_slist() {
        let mut cs = CriticalSection::default();
        cs.initialize(4000);
        assert_eq!(cs.spin, 4000);
        assert_eq!(cs.set_spin_count(100), 4000);
        cs.enter(1).unwrap();
        cs.enter(1).unwrap();
        assert_eq!(cs.depth, 2);
        assert!(cs.enter(2).is_err());
        cs.leave(2).unwrap_err();
        cs.leave(1).unwrap();
        cs.leave(1).unwrap();
        assert_eq!(cs.depth, 0);
        assert!(cs.leave(1).is_err());
        let mut lock = SrwLock::default();
        lock.acquire().unwrap();
        assert!(lock.acquire().is_err());
        lock.release().unwrap();
        assert_eq!(interlocked_step(1, true), 2);
        assert_eq!(interlocked_step(1, false), 0);
        let mut header = [0u8; 8];
        assert_eq!(slist_flush32(&mut header), None);
        header[0..4].copy_from_slice(&0x1000u32.to_le_bytes());
        header[6..8].copy_from_slice(&1u16.to_le_bytes());
        assert_eq!(slist_flush32(&mut header), Some(0x1000));
        assert_eq!(header[6..8], [2, 0]);
        let mut header64 = [0u8; 16];
        assert_eq!(slist_flush64(&mut header64), None);
        header64[0..8].copy_from_slice(&0x70001u64.to_le_bytes());
        header64[8..16].copy_from_slice(&0x2000u64.to_le_bytes());
        assert_eq!(slist_flush64(&mut header64), Some(0x2000));
        assert_eq!(u64::from_le_bytes(header64[0..8].try_into().unwrap()), 0x80000);
    }

    #[test]
    fn time_files_and_locale() {
        assert_eq!(system_time_file_time(0), FILETIME_EPOCH_TICKS);
        assert_eq!(performance_frequency(), 1_000_000);
        assert!(!is_debugger_present());
        assert!(is_processor_feature_present(6));
        assert!(!is_processor_feature_present(1));
        assert_eq!(file_type(true, true), 2);
        assert_eq!(file_type(false, true), 1);
        assert_eq!(file_type(false, false), 0);
        assert_eq!(set_file_pointer(10, 100, 0, 5), Some(5));
        assert_eq!(set_file_pointer(10, 100, 2, -5), Some(95));
        assert_eq!(set_file_pointer(0, 10, 1, -1), None);
        assert_eq!(create_file_access(0xC0000000), (true, true));
        assert_eq!(virtual_protection(0x20), Some("read-execute"));
        assert_eq!(virtual_protection(99), None);
        let flags = string_type_flags('A' as u32);
        assert_eq!(flags & 1, 1);
        assert_eq!(flags & 256, 256);
        assert_eq!(lc_map_string(0x200, "ab").unwrap(), "AB");
        assert_eq!(windows1252_decode_byte(0x80), '\u{20ac}');
        assert_eq!(windows1252_encode_char('\u{20ac}' as u32), (0x80, false));
        assert_eq!(windows1252_encode_char(0x4e2d), (63, true));
    }
}
