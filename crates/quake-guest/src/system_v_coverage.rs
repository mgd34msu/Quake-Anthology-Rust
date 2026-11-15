// SPDX-License-Identifier: GPL-2.0-or-later
//! System V runtime coverage.
//! Port of `src/guest/runtime/system-v/contracts.ts`
//! (`SystemVImportCoverage`, `UnsupportedSystemVService`) plus the
//! `SystemVGuestRuntime` library / version admission tables from
//! `src/guest/runtime/system-v/runtime.ts` (`libraries`).
//!
//! The libc bodies themselves live in `system_v_libc` (NEEDS-LIB-REGISTRATION).

/// Import support kind.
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

/// `SystemVImportCoverage` in
/// `src/guest/runtime/system-v/contracts.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SystemVImportCoverage {
    pub library: String,
    pub name: String,
    pub version: Option<String>,
    pub support: ImportSupport,
    pub reached: usize,
}

/// `UnsupportedSystemVService` message: `Unsupported SystemV service
/// at 0xaddr`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnsupportedSystemVService {
    pub library: String,
    pub symbol: String,
    pub address: u64,
}

impl UnsupportedSystemVService {
    pub fn message(&self) -> String {
        format!(
            "Unsupported SystemV service at 0x{:x}",
            self.address
        )
    }
}

/// `resolveSystemVLibrary` admission (legacy short names).
pub fn is_libc(name: &str) -> bool {
    name == "libc" || name == "libc.so"
}

/// System V libraries served by `SystemVGuestRuntime` (`libraries`).
pub fn system_v_libraries() -> [&'static str; 6] {
    [
        "libc.so.6",
        "libm.so.6",
        "libstdc++.so.6",
        "libgcc_s.so.1",
        "ld-linux.so.2",
        "ld-linux-x86-64.so.2",
    ]
}

/// Whether a library is one of the runtime-served System V libraries.
pub fn is_system_v_library(name: &str) -> bool {
    system_v_libraries().contains(&name)
}

/// Whether the symbol belongs to `libc.so.6` (exact TS library name).
pub fn is_system_v_libc(name: &str) -> bool {
    name == "libc.so.6"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_coverage() {
        assert_eq!(ImportSupport::Implemented.name(), "implemented");
        assert_eq!(ImportSupport::UnsupportedData.name(), "unsupported-data");
        let coverage = SystemVImportCoverage {
            library: "libc".to_string(),
            name: "mmap".to_string(),
            version: None,
            support: ImportSupport::Implemented,
            reached: 3,
        };
        assert_eq!(coverage.reached, 3);
        let unsupported = UnsupportedSystemVService {
            library: "libc".to_string(),
            symbol: "mmap".to_string(),
            address: 42,
        };
        assert_eq!(unsupported.message(), "Unsupported SystemV service at 0x2a");
        assert!(is_libc("libc"));
        assert!(!is_libc("libm"));
    }

    #[test]
    fn library_admission() {
        assert!(is_system_v_libc("libc.so.6"));
        assert!(!is_system_v_libc("libc"));
        assert!(is_system_v_library("libm.so.6"));
        assert!(is_system_v_library("ld-linux-x86-64.so.2"));
        assert!(!is_system_v_library("kernel32.dll"));
        assert_eq!(system_v_libraries().len(), 6);
        // Legacy helper still covers the short names (no behavior change).
        assert!(is_libc("libc"));
        assert!(is_libc("libc.so"));
    }
}
