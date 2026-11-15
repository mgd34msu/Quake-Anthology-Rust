// SPDX-License-Identifier: GPL-2.0-or-later
//! Windows guest contracts.
//! Port of `src/guest/runtime/windows/contracts.ts` (`canonical`,
//! capabilities subset, coverage, `UnsupportedWindowsImport`).

use std::collections::HashMap;

/// Windows capabilities (subset).
#[derive(Clone, Debug, Default)]
pub struct WindowsCapabilities {
    pub now_milliseconds: Option<i64>,
    pub performance_counter: Option<i64>,
    pub performance_frequency: Option<i64>,
    pub command_line: String,
    pub environment: HashMap<String, String>,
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
