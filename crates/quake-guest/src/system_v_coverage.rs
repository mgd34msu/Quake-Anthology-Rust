// SPDX-License-Identifier: GPL-2.0-or-later
//! System V runtime coverage.
//! Port of `src/guest/runtime/system-v/contracts.ts`
//! (`SystemVImportCoverage`, `UnsupportedSystemVService`).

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

/// `resolveSystemVLibrary` admission.
pub fn is_libc(name: &str) -> bool {
    name == "libc" || name == "libc.so"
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
}
