// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod provider validation.
//! Port of `validateNativeModDeclaration` from
//! `src/compat/q2/native-mod-provider.ts` (record subset).

use std::collections::HashSet;

/// Actor record header (subset).
#[derive(Clone, Debug)]
pub struct NativeRecord {
    pub id: String,
    pub stride: usize,
    pub capacity: usize,
    pub first_slot: usize,
}

/// Validate one record header.
pub fn validate_record(record: &NativeRecord) -> Result<(), String> {
    if record.id.is_empty() {
        return Err("Invalid native mod actor record".to_string());
    }
    if record.stride < 4 {
        return Err("Invalid native mod actor record".to_string());
    }
    if !(1..=65536).contains(&record.capacity) {
        return Err("Invalid native mod actor record".to_string());
    }
    Ok(())
}

/// Validate field placement: offset + length must fit stride,
/// with no overlapping bytes.
pub fn validate_fields(record: &NativeRecord, fields: &[(usize, usize)]) -> Result<(), String> {
    let mut occupied: HashSet<usize> = HashSet::new();
    for &(offset, length) in fields {
        if length < 1 || offset + length > record.stride {
            return Err("Native mod field exceeds its source record".to_string());
        }
        for byte in offset..offset + length {
            if !occupied.insert(byte) {
                return Err("Overlapping native mod fields".to_string());
            }
        }
    }
    Ok(())
}

/// `NativeModProvider` shell: closed lifecycle.
#[derive(Clone, Debug)]
pub struct NativeModProvider {
    closed: bool,
}

impl NativeModProvider {
    pub fn new() -> Self {
        Self { closed: false }
    }

    pub fn close(&mut self) {
        self.closed = true;
    }

    pub fn tick(&self) -> Result<(), String> {
        if self.closed {
            return Err("Native mod provider is closed".to_string());
        }
        Err("Native mod execution is not wired".to_string())
    }
}

impl Default for NativeModProvider {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_and_fields() {
        let record = NativeRecord {
            id: "r".to_string(),
            stride: 16,
            capacity: 64,
            first_slot: 0,
        };
        assert!(validate_record(&record).is_ok());
        let bad = NativeRecord {
            id: "r".to_string(),
            stride: 2,
            capacity: 64,
            first_slot: 0,
        };
        assert!(validate_record(&bad).is_err());
        assert!(validate_fields(&record, &[(0, 4), (4, 4)]).is_ok());
        assert!(validate_fields(&record, &[(0, 4), (2, 4)]).is_err());
        assert!(validate_fields(&record, &[(12, 8)]).is_err());
        let mut provider = NativeModProvider::new();
        assert!(provider.tick().is_err());
        provider.close();
        assert!(provider.tick().is_err());
    }
}
