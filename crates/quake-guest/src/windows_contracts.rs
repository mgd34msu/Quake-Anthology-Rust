// SPDX-License-Identifier: GPL-2.0-or-later
//! Windows guest contracts.
//! Port of `src/guest/runtime/windows/contracts.ts` (`canonical`,
//! capabilities subset, coverage, `UnsupportedWindowsImport`).
//! File and stdio capabilities are host closures (`openFile` /
//! `standardOutput` / `standardInput` in TS) so the runtime never
//! touches the host filesystem directly.

use std::collections::HashMap;
use std::fmt;

/// Windows file capability (`WindowsFile` in `contracts.ts`).
/// Offset-based reads and writes mirror the TS interface and the
/// `windows_files` handle table (`Uint8Array.slice` short reads).
pub trait WindowsFile {
    fn read(&self, offset: usize, length: usize) -> Vec<u8>;
    fn write(&mut self, offset: usize, bytes: &[u8]) -> usize;
    fn size(&self) -> usize;
    fn truncate(&mut self, length: usize);
    fn flush(&mut self);
    fn close(&mut self);
}

/// `CreateFileA` open options (`openFile` second argument in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowsOpenOptions {
    pub read: bool,
    pub write: bool,
    pub creation: u32,
}

/// Windows capabilities (subset). File and stdio entries are host
/// closures; clock and environment entries stay as values.
pub struct WindowsCapabilities {
    pub now_milliseconds: Option<i64>,
    pub performance_counter: Option<i64>,
    pub performance_frequency: Option<i64>,
    pub command_line: String,
    pub environment: HashMap<String, String>,
    /// `openFile(path, {read, write, creation})`: `None` when the
    /// host cannot open the path (`null` in TS).
    pub open_file:
        Option<Box<dyn FnMut(&str, &WindowsOpenOptions) -> Option<Box<dyn WindowsFile>>>>,
    /// `standardOutput(stream, bytes)`: `stream` is `"stdout"` or
    /// `"stderr"` (TS literal union).
    pub standard_output: Option<Box<dyn FnMut(&str, &[u8])>>,
    /// `standardInput(length)`: next input bytes (empty = EOF).
    pub standard_input: Option<Box<dyn FnMut(usize) -> Vec<u8>>>,
}

impl WindowsCapabilities {
    /// No host capabilities (every closure is absent).
    pub fn none() -> Self {
        Self {
            now_milliseconds: None,
            performance_counter: None,
            performance_frequency: None,
            command_line: String::new(),
            environment: HashMap::new(),
            open_file: None,
            standard_output: None,
            standard_input: None,
        }
    }
}

impl Default for WindowsCapabilities {
    fn default() -> Self {
        Self::none()
    }
}

impl fmt::Debug for WindowsCapabilities {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WindowsCapabilities")
            .field("now_milliseconds", &self.now_milliseconds)
            .field("performance_counter", &self.performance_counter)
            .field("performance_frequency", &self.performance_frequency)
            .field("command_line", &self.command_line)
            .field("environment", &self.environment)
            .field("open_file", &self.open_file.is_some())
            .field("standard_output", &self.standard_output.is_some())
            .field("standard_input", &self.standard_input.is_some())
            .finish()
    }
}

/// Import coverage record.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowsImportCoverage {
    pub library: String,
    pub name: String,
    pub supported: bool,
    pub reached: usize,
    pub failed: usize,
    pub last_failure: Option<String>,
}

/// `UnsupportedWindowsImport`.
#[derive(Clone, Debug, PartialEq)]
pub struct UnsupportedWindowsImport {
    pub library: String,
    pub symbol: String,
    pub detail: String,
}

impl UnsupportedWindowsImport {
    pub fn new(library: &str, symbol: &str) -> Self {
        Self {
            library: library.to_string(),
            symbol: symbol.to_string(),
            detail: "runtime service is not implemented".to_string(),
        }
    }

    pub fn message(&self) -> String {
        format!(
            "Unsupported Windows guest import {}!{}: {}",
            self.library, self.symbol, self.detail
        )
    }
}

/// Initialize gate: instruction budget must be positive.
pub fn initialize_valid(budget: u64) -> Result<(), String> {
    if budget == 0 {
        return Err("Windows instruction budget is required".to_string());
    }
    Ok(())
}

/// `canonical`: lowercase the `.dll` basename (`\` / `/` separators).
pub fn canonical_library(library: &str) -> String {
    let normalized = library.replace('\\', "/");
    let base = normalized.rsplit('/').next().unwrap_or(library);
    let lowered = base.to_ascii_lowercase();
    if lowered.ends_with(".dll") {
        lowered
    } else {
        format!("{lowered}.dll")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_and_gates() {
        let unsupported = UnsupportedWindowsImport::new("kernel32", "CreateFileA");
        assert_eq!(
            unsupported.message(),
            "Unsupported Windows guest import kernel32!CreateFileA: runtime service is not implemented"
        );
        let coverage = WindowsImportCoverage {
            library: "kernel32".to_string(),
            name: "CreateFileA".to_string(),
            supported: false,
            reached: 1,
            failed: 1,
            last_failure: Some("not implemented".to_string()),
        };
        assert!(!coverage.supported);
        assert!(initialize_valid(0).is_err());
        assert!(initialize_valid(100).is_ok());
    }

    #[test]
    fn canonical_names() {
        assert_eq!(canonical_library("kernel32.dll"), "kernel32.dll");
        assert_eq!(canonical_library("C:\\Windows\\KERNEL32"), "kernel32.dll");
        assert_eq!(canonical_library("ucrtbase.dll"), "ucrtbase.dll");
        assert_eq!(canonical_library("libstdc++"), "libstdc++.dll");
    }
}
